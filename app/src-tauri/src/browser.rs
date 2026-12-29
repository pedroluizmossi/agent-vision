//! O Navegador dentro da janela: cada aba é uma webview do próprio CEF, posta sobre o lugar que a UI reserva para ela.
//!
//! - **A página não alcança o app.** Os comandos do Tauri só atendem a webview da UI ([`only_ui`]), a capacidade em
//!   `capabilities/default.json` é só dela, e uma aba não abre os endereços internos do app ([`may_open`]).
//! - **O perfil é separado** do da UI (cookies, armazenamento, permissões). O acesso da UI ao daemon sem perguntar, que o `main.rs`
//!   libera para todos os perfis, é desfeito aqui.
//! - **Os agents controlam as mesmas abas** pelo servidor de [`server`], que fala só o pedaço do CDP que o plugin usa. Não há porta de
//!   depuração do CEF: ela daria acesso também à janela do app.
//! - **Uma aba fora da tela** fica parada, sem gastar CPU, a não ser que um agent esteja ligado a ela: aí ela é desenhada fora da área
//!   visível, porque uma página escondida não gera imagem.
//! - **Nunca espere a thread principal com a trava de [`Inner`]:** os avisos do CEF chegam por ela e pegam a mesma trava.

mod server;

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Url, Webview, WebviewUrl};
use tauri_runtime_cef::{DevToolsProtocol, WebviewCefExt};

/// A webview da UI, a única que chama os comandos.
const UI: &str = "main";
/// A UI relê o estado quando recebe este aviso.
const CHANGED: &str = "av://browser";
/// O tamanho de uma aba que só um agent usa.
const HIDDEN_SIZE: PhysicalSize<u32> = PhysicalSize::new(1280, 800);
const HIDDEN_AT: PhysicalPosition<i32> = PhysicalPosition::new(-20_000, 0);
const MAX_TABS: usize = 32;

/// Quem está ligado a uma aba pelo servidor recebe tudo o que o CDP dela diz.
type Listeners = Arc<Mutex<Vec<Sender<Vec<u8>>>>>;

#[derive(Clone)]
struct Tab {
    id: String,
    webview: Webview,
    title: String,
    loading: bool,
    listeners: Listeners,
}

/// Onde a UI reservou o espaço, em pixels físicos da janela.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Place {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[derive(Default)]
struct Inner {
    tabs: Vec<Tab>,
    active: Option<String>,
    place: Option<Place>,
    created: u64,
}

#[derive(Default)]
pub struct Browser {
    inner: Mutex<Inner>,
    server: OnceLock<Result<String, String>>,
}

#[derive(Serialize)]
pub struct TabState {
    id: String,
    title: String,
    url: String,
    active: bool,
    loading: bool,
}

/// Só a UI chama os comandos: uma aba com um site recebe a recusa, qualquer que seja o endereço dela.
pub fn only_ui(commands: impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static) -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    move |invoke| {
        if invoke.message.webview_ref().label() == UI {
            return commands(invoke);
        }
        invoke.resolver.reject("comando indisponível nesta página");
        true
    }
}

/// Os plugins do Tauri trocam `alert`, `confirm` e `Notification` em toda webview. Numa página de fora, o `confirm` trocado devolve
/// uma promessa, que conta como "sim": ela apagaria sem perguntar. Este plugin entra antes deles e guarda os originais, que
/// [`RESTORE`] devolve às abas.
pub fn keep_natives<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("av-natives").initialization_script(KEEP).build()
}

const KEEP: &str = "if (location.hostname !== 'tauri.localhost') Object.defineProperty(window, '__avNatives', \
    { value: { alert: window.alert, confirm: window.confirm, prompt: window.prompt, Notification: window.Notification }, configurable: true });";
const RESTORE: &str = "for (const [name, value] of Object.entries(window.__avNatives ?? {})) \
    if (value) Object.defineProperty(window, name, { value, writable: true, configurable: true, enumerable: name !== 'Notification' }); \
    delete window.__avNatives; delete window.__TAURI__;";

/// O que uma aba pode abrir: a web, e nunca o que o app serve para si (`tauri.localhost`, `ipc.localhost`...).
fn may_open(url: &Url) -> bool {
    match url.scheme() {
        "http" | "https" => url.host_str().is_some_and(|host| {
            let host = host.trim_end_matches('.').to_ascii_lowercase();
            !["tauri.localhost", "ipc.localhost", "asset.localhost"].contains(&host.as_str())
        }),
        "about" | "blob" | "data" => true,
        _ => false,
    }
}

fn read_url(raw: &str) -> Result<Url, String> {
    let text = av_official_plugins::browser::normalize_url(raw.trim()).map_err(|e| e.message)?;
    let url = Url::parse(&text).map_err(|_| "endereço inválido".to_owned())?;
    if may_open(&url) { Ok(url) } else { Err("este endereço não abre no navegador".into()) }
}

fn changed(app: &AppHandle) {
    let _ = app.emit_to(UI, CHANGED, ());
}

impl Browser {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tab(&self, id: &str) -> Option<Tab> {
        self.lock().tabs.iter().find(|tab| tab.id == id).cloned()
    }

    fn active(&self) -> Option<Tab> {
        let inner = self.lock();
        inner.tabs.iter().find(|tab| Some(&tab.id) == inner.active.as_ref()).cloned()
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut Tab)) {
        if let Some(tab) = self.lock().tabs.iter_mut().find(|tab| tab.id == id) {
            change(tab);
        }
    }

    /// Põe a aba ativa no lugar reservado e tira as outras da frente.
    fn layout(&self) {
        let (tabs, active, place) = {
            let inner = self.lock();
            (inner.tabs.clone(), inner.active.clone(), inner.place)
        };
        for tab in tabs {
            let watched = !tab.listeners.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
            let bounds = match place.filter(|_| Some(&tab.id) == active.as_ref()) {
                Some(p) => Some((PhysicalPosition::new(p.x, p.y), PhysicalSize::new(p.width, p.height))),
                None if watched => Some((HIDDEN_AT, HIDDEN_SIZE)),
                None => None,
            };
            let done = match bounds {
                Some((position, size)) => tab
                    .webview
                    .set_bounds(tauri::Rect { position: position.into(), size: size.into() })
                    .and_then(|()| tab.webview.show()),
                None => tab.webview.hide(),
            };
            if let Err(e) = done {
                tracing::warn!("não deu para posicionar a aba do navegador: {e}");
            }
        }
    }

    fn select(&self, id: &str) -> Result<(), String> {
        {
            let mut inner = self.lock();
            if !inner.tabs.iter().any(|tab| tab.id == id) {
                return Err("essa aba não existe mais".into());
            }
            inner.active = Some(id.to_owned());
        }
        self.layout();
        Ok(())
    }

    fn close(&self, id: &str) -> Result<(), String> {
        let tab = {
            let mut inner = self.lock();
            let at = inner.tabs.iter().position(|tab| tab.id == id).ok_or("essa aba não existe mais")?;
            let tab = inner.tabs.remove(at);
            if inner.active.as_deref() == Some(id) {
                // A vizinha, como num navegador.
                inner.active = inner.tabs.get(at).or(inner.tabs.last()).map(|tab| tab.id.clone());
            }
            tab
        };
        // Quem está ligado à aba percebe que ela acabou.
        tab.listeners.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let _ = tab.webview.close();
        self.layout();
        Ok(())
    }

    /// O que a UI e o servidor mostram. Pergunta o endereço à thread principal: não chame de um aviso do CEF.
    fn tabs(&self) -> Vec<TabState> {
        let (tabs, active) = {
            let inner = self.lock();
            (inner.tabs.clone(), inner.active.clone())
        };
        let state = |tab: Tab| TabState {
            url: tab.webview.url().map(String::from).unwrap_or_default(),
            active: Some(&tab.id) == active.as_ref(),
            id: tab.id,
            title: tab.title,
            loading: tab.loading,
        };
        tabs.into_iter().map(state).collect()
    }
}

/// Abre uma aba e a deixa ativa. Espera a thread principal: não chame dela.
fn open(app: &AppHandle, url: Option<Url>) -> Result<String, String> {
    let browser = app.state::<Browser>();
    let window = app.get_window(UI).ok_or("a janela do app fechou")?;
    let id = {
        let mut inner = browser.lock();
        if inner.tabs.len() >= MAX_TABS {
            return Err(format!("no máximo {MAX_TABS} abas"));
        }
        inner.created += 1;
        format!("aba-{}", inner.created)
    };
    let blank = WebviewUrl::External(Url::parse("about:blank").expect("endereço fixo"));
    let (popups, titles, loads) = (app.clone(), (app.clone(), id.clone()), (app.clone(), id.clone()));
    let builder = WebviewBuilder::new(format!("browser-{id}"), blank)
        // Uma pasta própria dentro do cache do CEF: outro perfil.
        .data_directory("browser".into())
        .focused(false)
        .position(HIDDEN_AT)
        .size(HIDDEN_SIZE)
        .initialization_script(RESTORE)
        // Nem num quadro: a interface do app não aparece dentro de um site.
        .on_web_resource_request(|_, response| {
            *response.status_mut() = tauri::http::StatusCode::FORBIDDEN;
            *response.body_mut() = Vec::new().into();
        })
        .on_navigation(may_open)
        .on_new_window(move |url, _| {
            // Uma janela nova vira uma aba. Noutra thread, porque abrir espera por esta.
            let app = popups.clone();
            std::thread::spawn(move || {
                if may_open(&url) && let Err(e) = open(&app, Some(url)) {
                    tracing::warn!("não deu para abrir a aba pedida pela página: {e}");
                }
            });
            NewWindowResponse::Deny
        })
        .on_document_title_changed(move |_, title| {
            let (app, id) = &titles;
            app.state::<Browser>().update(id, |tab| tab.title = title.chars().take(300).collect());
            changed(app);
        })
        .on_page_load(move |_, load| {
            let (app, id) = &loads;
            let loading = matches!(load.event(), PageLoadEvent::Started);
            app.state::<Browser>().update(id, |tab| tab.loading = loading);
            changed(app);
        });
    let webview = window.add_child(builder).map_err(|e| format!("não deu para abrir a aba: {e}"))?;
    let listeners = Listeners::default();
    let prepared = ask_for_loopback(&webview).and_then(|()| {
        let listeners = listeners.clone();
        webview.on_dev_tools_protocol(move |protocol| {
            if let DevToolsProtocol::Message(message) = protocol {
                listeners.lock().unwrap_or_else(|e| e.into_inner()).retain(|to| to.send(message.to_vec()).is_ok());
            }
        })
    });
    if let Err(e) = prepared {
        let _ = webview.close();
        return Err(format!("não deu para preparar a aba: {e}"));
    }
    {
        let mut inner = browser.lock();
        inner.tabs.push(Tab { id: id.clone(), webview: webview.clone(), title: String::new(), loading: false, listeners });
        inner.active = Some(id.clone());
    }
    browser.layout();
    if let Some(url) = url {
        webview.navigate(url).map_err(|e| e.to_string())?;
    }
    changed(app);
    Ok(id)
}

/// Um site volta a precisar de permissão para falar com os programas deste computador.
fn ask_for_loopback(webview: &Webview) -> tauri::Result<()> {
    use tauri_runtime_cef::cef::*;
    let (tx, rx) = std::sync::mpsc::channel();
    webview.with_cef_webview(move |webview| {
        let context = webview.browser().host().and_then(|host| host.request_context());
        if let Some(context) = &context {
            context.set_content_setting(None, None, ContentSettingTypes::LOOPBACK_NETWORK, ContentSettingValues::ASK);
        }
        let _ = tx.send(context.is_some());
    })?;
    // Antes de abrir qualquer página.
    if rx.recv().unwrap_or(false) { Ok(()) } else { Err(tauri::Error::Io(std::io::Error::other("sem acesso às permissões da aba"))) }
}

// ------------------------------------------------------------------ comandos da UI
// Todos fora da thread principal (`async`): eles esperam por ela.

/// O endereço por onde o plugin controla as abas. Leva um segredo: vai só para o daemon.
#[tauri::command(async)]
pub fn browser_endpoint(app: AppHandle, browser: tauri::State<'_, Browser>) -> Result<String, String> {
    browser.server.get_or_init(|| server::start(app).map_err(|e| format!("não deu para abrir o controle do navegador: {e}"))).clone()
}

#[tauri::command(async)]
pub fn browser_tabs(browser: tauri::State<'_, Browser>) -> Vec<TabState> {
    browser.tabs()
}

/// `None`: o painel saiu da tela, ou algo da UI passou por cima dele.
#[tauri::command(async)]
pub fn browser_place(browser: tauri::State<'_, Browser>, place: Option<Place>) {
    let place = place.filter(|p| p.width > 0 && p.height > 0);
    if std::mem::replace(&mut browser.lock().place, place) != place {
        browser.layout();
    }
}

#[tauri::command(async)]
pub fn browser_open(app: AppHandle, url: Option<String>) -> Result<String, String> {
    let url = url.filter(|url| !url.trim().is_empty()).map(|url| read_url(&url)).transpose()?;
    open(&app, url)
}

#[tauri::command(async)]
pub fn browser_go(app: AppHandle, browser: tauri::State<'_, Browser>, url: Option<String>, action: Option<String>) -> Result<(), String> {
    let url = url.map(|url| read_url(&url)).transpose()?;
    let Some(tab) = browser.active() else {
        return url.map_or(Ok(()), |url| open(&app, Some(url)).map(drop));
    };
    let done = match (url, action.as_deref()) {
        (Some(url), _) => tab.webview.navigate(url),
        (None, Some("back")) => tab.webview.go_back(),
        (None, Some("forward")) => tab.webview.go_forward(),
        (None, Some("reload")) => tab.webview.reload(),
        _ => return Err("ação desconhecida".into()),
    };
    done.map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn browser_select(app: AppHandle, browser: tauri::State<'_, Browser>, id: String) -> Result<(), String> {
    browser.select(&id)?;
    changed(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn browser_close(app: AppHandle, browser: tauri::State<'_, Browser>, id: String) -> Result<(), String> {
    browser.close(&id)?;
    changed(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uma_aba_so_abre_a_web_e_nunca_o_que_o_app_serve() {
        for good in ["https://example.com/", "http://localhost:3000/", "http://127.0.0.1:8080/x", "about:blank"] {
            assert!(may_open(&Url::parse(good).unwrap()), "{good}");
        }
        for bad in ["http://tauri.localhost/", "https://TAURI.localhost./x", "http://ipc.localhost/", "tauri://localhost/", "file:///etc/passwd", "chrome://settings", "javascript:alert(1)"] {
            assert!(!may_open(&Url::parse(bad).unwrap()), "{bad}");
        }
        assert_eq!(read_url(" localhost:3000 ").unwrap().as_str(), "http://localhost:3000/");
        assert!(read_url("tauri.localhost").is_err());
    }

    /// A capacidade por janela valeria para as abas, que moram na mesma janela.
    #[test]
    fn a_capacidade_e_so_da_webview_da_ui() {
        let capability: serde_json::Value = serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        assert_eq!(capability["webviews"], serde_json::json!([UI]));
        assert!(capability.get("windows").is_none() && capability.get("remote").is_none());
    }
}
