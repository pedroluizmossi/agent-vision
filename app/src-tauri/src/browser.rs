//! O Navegador dentro da janela: cada aba é uma webview do próprio CEF, posta sobre o lugar que a UI reserva para ela.
//!
//! - **A página não alcança o app.** Os comandos do Tauri só atendem a webview da UI ([`only_ui`]), a capacidade em
//!   `capabilities/default.json` é só dela, e uma aba não abre os endereços internos do app ([`may_open`]).
//! - **O perfil é separado** do da UI (cookies, armazenamento, permissões). O acesso da UI ao daemon sem perguntar, que o `main.rs`
//!   libera para todos os perfis, é desfeito aqui.
//! - **Os agents controlam as mesmas abas** pelo servidor de [`server`], que fala só o pedaço do CDP que o plugin usa. Não há porta de
//!   depuração do CEF: ela daria acesso também à janela do app.
//! - **A aba de uma tarefa abre atrás** da que o usuário vê, e é aqui que fica de quem ela é (ADR 0087): o plugin para quando ninguém o
//!   usa, e as abas continuam.
//! - **Uma aba fora da tela** fica parada, sem gastar CPU, a não ser que um agent esteja ligado a ela: aí ela é desenhada fora da área
//!   visível, porque uma página escondida não gera imagem.
//! - **Nunca espere a thread principal com a trava de [`Inner`]:** os avisos do CEF chegam por ela e pegam a mesma trava.

mod focus;
mod server;

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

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
/// Quanto esperar a página ou a thread principal por algo que só enfeita a barra.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(3);
/// Teto do ícone de um site, em bytes, e do endereço dele.
const MAX_ICON: usize = 32 * 1024;

/// Quem está ligado a uma aba pelo servidor recebe tudo o que o CDP dela diz.
type Listeners = Arc<Mutex<Vec<Sender<Vec<u8>>>>>;

#[derive(Clone)]
struct Tab {
    id: String,
    webview: Webview,
    title: String,
    loading: bool,
    listeners: Listeners,
    /// As tarefas que trabalham nela.
    tasks: Vec<String>,
    /// Foi um agent que a abriu.
    agent: bool,
    site: Site,
    /// O tamanho de tela escolhido, em pixels CSS, e o que a página já recebeu, com a escala do desenho.
    device: Option<(u32, u32)>,
    sized: Option<(u32, u32, f64)>,
}

/// O que a barra mostra da página em que a aba está.
#[derive(Clone, Default)]
struct Site {
    /// Quantas páginas a aba já começou a abrir.
    visit: u64,
    /// O ícone do site, em `data:`, e o endereço de onde ele veio.
    icon: Option<(String, String)>,
}

impl Site {
    /// Guarda o ícone, a não ser que a aba já esteja noutra página: a busca leva segundos num site lento.
    fn keep(&mut self, visit: u64, icon: Option<(String, String)>) -> bool {
        let current = self.visit == visit;
        if current {
            self.icon = icon;
        }
        current
    }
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
    /// Um reposicionamento por vez: dois ao mesmo tempo se misturariam, e o "esconder" do mais velho poderia chegar por último.
    placing: Mutex<()>,
}

#[derive(Serialize)]
pub struct TabState {
    id: String,
    title: String,
    url: String,
    active: bool,
    loading: bool,
    can_back: bool,
    can_forward: bool,
    tasks: Vec<String>,
    agent: bool,
    icon: Option<String>,
    device: Option<(u32, u32)>,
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
        // Antes de ler o estado. A thread principal nunca pega esta trava: dá para esperar por ela aqui dentro.
        let _turn = self.placing.lock().unwrap_or_else(|e| e.into_inner());
        let (tabs, active, place) = {
            let inner = self.lock();
            (inner.tabs.clone(), inner.active.clone(), inner.place)
        };
        for tab in tabs {
            let watched = !tab.listeners.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
            let place = place.filter(|_| Some(&tab.id) == active.as_ref());
            let bounds = match place {
                Some(p) => Some((PhysicalPosition::new(p.x, p.y), PhysicalSize::new(p.width, p.height))),
                None if watched => Some((HIDDEN_AT, self.hidden_size(&tab))),
                None => None,
            };
            self.resize(&tab, bounds.map(|(_, size)| size));
            let done = match bounds {
                Some((position, size)) => tab
                    .webview
                    .set_bounds(tauri::Rect { position: position.into(), size: size.into() })
                    .and_then(|()| tab.webview.show())
                    .and_then(|()| if place.is_some() { raise(&tab.webview) } else { Ok(()) }),
                None => tab.webview.hide(),
            };
            if let Err(e) = done {
                tracing::warn!("não deu para posicionar a aba do navegador: {e}");
            }
        }
    }

    /// Devolve a aba à vista para cima da janela do app.
    fn raise(&self) {
        let _turn = self.placing.lock().unwrap_or_else(|e| e.into_inner());
        if self.lock().place.is_some() && let Some(tab) = self.active() && let Err(e) = raise(&tab.webview) {
            tracing::warn!("não deu para trazer a aba do navegador para a frente: {e}");
        }
    }

    /// Quanto o desenho da aba está encolhido.
    fn scale(&self, id: &str) -> f64 {
        self.tab(id).and_then(|tab| tab.sized).map_or(1.0, |(_, _, scale)| scale)
    }

    fn hidden_size(&self, tab: &Tab) -> PhysicalSize<u32> {
        let Some((width, height)) = tab.device else { return HIDDEN_SIZE };
        let factor = tab.webview.window().scale_factor().unwrap_or(1.0);
        // A escala que ela tinha à vista continua: mudá-la na saída e de novo na volta deixava a página sem desenho.
        let scale = tab.sized.filter(|(w, h, _)| (*w, *h) == (width, height)).map_or(1.0, |(_, _, scale)| scale);
        tauri::LogicalSize::new(f64::from(width) * scale, f64::from(height) * scale).to_physical(factor)
    }

    /// Dá à página o tamanho de tela escolhido, encolhendo o desenho até caber no lugar dela. Fora da tela, nada muda.
    fn resize(&self, tab: &Tab, place: Option<PhysicalSize<u32>>) {
        let wanted = match (tab.device, place) {
            (Some((width, height)), Some(place)) => {
                let factor = tab.webview.window().scale_factor().unwrap_or(1.0);
                let fit = (f64::from(place.width) / factor / f64::from(width)).min(f64::from(place.height) / factor / f64::from(height));
                // Em centésimos: o arredondamento do lugar não muda a escala a cada pixel.
                Some((width, height, (fit.min(1.0) * 100.0).round().max(10.0) / 100.0))
            }
            (Some(_), None) => return,
            (None, _) => None,
        };
        if wanted == tab.sized {
            return;
        }
        let (method, params) = match wanted {
            Some((width, height, scale)) => ("Emulation.setDeviceMetricsOverride", av_official_plugins::browser::device_metrics(width, height, scale)),
            None => ("Emulation.clearDeviceMetricsOverride", serde_json::json!({})),
        };
        match command(&tab.webview, method, &params) {
            Ok(_) => self.update(&tab.id, |tab| tab.sized = wanted),
            Err(e) => tracing::warn!("não deu para mudar o tamanho da aba: {e}"),
        }
    }

    /// Uma tarefa passa a trabalhar nesta aba, e em nenhuma outra.
    fn assign(&self, id: &str, task: &str) -> Result<(), String> {
        let mut inner = self.lock();
        if !inner.tabs.iter().any(|tab| tab.id == id) {
            return Err("essa aba não existe mais".into());
        }
        for tab in &mut inner.tabs {
            tab.tasks.retain(|own| own != task);
            if tab.id == id {
                tab.tasks.push(task.to_owned());
            }
        }
        Ok(())
    }

    fn set_device(&self, id: &str, device: Option<(u32, u32)>) -> Result<(), String> {
        self.tab(id).ok_or("essa aba não existe mais")?;
        self.update(id, |tab| tab.device = device);
        self.layout();
        Ok(())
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
    /// `bar`: também se dá para voltar e avançar, outra pergunta a ela, que só a barra da aba ativa usa.
    fn tabs(&self, bar: bool) -> Vec<TabState> {
        let (tabs, active) = {
            let inner = self.lock();
            (inner.tabs.clone(), inner.active.clone())
        };
        let state = |tab: Tab| {
            let active = Some(&tab.id) == active.as_ref();
            let (can_back, can_forward) = if bar && active { ways(&tab.webview) } else { (false, false) };
            TabState {
                url: tab.webview.url().map(String::from).unwrap_or_default(),
                active,
                can_back,
                can_forward,
                tasks: tab.tasks,
                agent: tab.agent,
                icon: tab.site.icon.map(|(_, icon)| icon),
                device: tab.device,
                id: tab.id,
                title: tab.title,
                loading: tab.loading,
            }
        };
        tabs.into_iter().map(state).collect()
    }
}

/// Põe a janela da aba acima da do app. Depois do clique de um agent numa página, o Chromium sobe a janela do app no primeiro clique do
/// usuário nela, e a página some atrás. No Windows, o runtime já prende a ordem.
#[cfg(target_os = "linux")]
fn raise(webview: &Webview) -> tauri::Result<()> {
    use tauri_runtime_cef::cef::{ImplBrowser, ImplBrowserHost};
    webview.with_cef_webview(|webview| {
        let Some(window) = webview.browser().host().map(|host| host.window_handle()).filter(|window| *window != 0) else { return };
        let Ok(xlib) = x11_dl::xlib::Xlib::open() else { return };
        // SAFETY: a conexão é aberta e fechada aqui, e uma janela que já fechou só gera um erro do X, que o runtime trata.
        unsafe {
            let display = (xlib.XOpenDisplay)(std::ptr::null());
            if !display.is_null() {
                (xlib.XRaiseWindow)(display, window);
                (xlib.XCloseDisplay)(display);
            }
        }
    })
}

#[cfg(not(target_os = "linux"))]
fn raise(_: &Webview) -> tauri::Result<()> {
    Ok(())
}

/// A janela da aba no sistema. 0: não há, ou a thread principal não respondeu.
#[cfg(target_os = "linux")]
fn window_of(webview: &Webview) -> u64 {
    use tauri_runtime_cef::cef::{ImplBrowser, ImplBrowserHost};
    let (tx, rx) = std::sync::mpsc::channel();
    let asked = webview.with_cef_webview(move |webview| {
        let _ = tx.send(webview.browser().host().map_or(0, |host| host.window_handle()));
    });
    asked.ok().and_then(|()| rx.recv_timeout(ANSWER_TIMEOUT).ok()).unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn window_of(_: &Webview) -> u64 {
    0
}

/// Se há para onde voltar e avançar. Pergunta à thread principal.
fn ways(webview: &Webview) -> (bool, bool) {
    use tauri_runtime_cef::cef::ImplBrowser;
    let (tx, rx) = std::sync::mpsc::channel();
    let asked = webview.with_cef_webview(move |webview| {
        let browser = webview.browser();
        let _ = tx.send((browser.can_go_back() != 0, browser.can_go_forward() != 0));
    });
    asked.ok().and_then(|()| rx.recv_timeout(ANSWER_TIMEOUT).ok()).unwrap_or_default()
}

/// Manda um comando do CDP à aba e devolve o número dele.
fn command(webview: &Webview, method: &str, params: &serde_json::Value) -> Result<i32, String> {
    let id = tauri_runtime_cef::allocate_devtools_message_id().map_err(|e| e.to_string())?;
    let message = serde_json::json!({ "id": id, "method": method, "params": params }).to_string();
    webview.send_dev_tools_message(message.as_bytes()).map_err(|e| e.to_string())?;
    Ok(id)
}

/// O endereço do ícone que a página declara.
const ICON_HREF: &str = "(() => { const l = [...document.querySelectorAll('link[rel~=\"icon\" i]')]; \
    return (l.find((i) => /32|48|64/.test(i.sizes?.value ?? '')) ?? l.at(-1))?.href ?? new URL('/favicon.ico', location.href).href; })()";

/// O texto a que um script chega na página. Espera a resposta: rode noutra thread.
fn ask(tab: &Tab, script: &str, wait: bool) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    tab.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(tx);
    let params = serde_json::json!({ "expression": script, "returnByValue": true, "awaitPromise": wait });
    let answer = command(&tab.webview, "Runtime.evaluate", &params).ok().and_then(|asked| {
        let deadline = std::time::Instant::now() + ANSWER_TIMEOUT;
        loop {
            let message = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).ok()?;
            let Ok(reply) = serde_json::from_slice::<serde_json::Value>(&message) else { continue };
            if reply["id"] == asked {
                return reply["result"]["result"]["value"].as_str().map(str::to_owned);
            }
        }
    });
    drop(rx);
    server::forget_closed(tab);
    answer
}

/// Busca o ícone do site com o perfil da própria aba, e o guarda. Espera a página: rode noutra thread.
fn fetch_icon(app: &AppHandle, id: &str) {
    let browser = app.state::<Browser>();
    let Some(tab) = browser.tab(id) else { return };
    let href = ask(&tab, ICON_HREF, false);
    let href = href.filter(|href| href.len() <= MAX_ICON && Url::parse(href).is_ok_and(|url| may_open(&url)));
    if href.is_some() && href.as_deref() == tab.site.icon.as_ref().map(|(from, _)| from.as_str()) {
        return;
    }
    let icon = href.and_then(|href| {
        // O CEF não abre um ícone em SVG: esse a página lê, e o app o mostra num `<img>`, onde ele não roda script.
        let read = || ask(&tab, av_official_plugins::browser::ICON, true).filter(|icon| icon.starts_with("data:image/") && icon.len() <= 3 * MAX_ICON);
        download_icon(&tab.webview, &href).or_else(read).map(|icon| (href, icon))
    });
    let mut kept = false;
    browser.update(id, |now| kept = now.site.keep(tab.site.visit, icon));
    if kept {
        changed(app);
    }
}

fn download_icon(webview: &Webview, href: &str) -> Option<String> {
    use tauri_runtime_cef::cef::*;
    type Answer = Arc<Mutex<Option<Sender<Vec<u8>>>>>;
    wrap_download_image_callback! {
        struct Downloaded {
            answer: Answer,
        }

        impl DownloadImageCallback {
            fn on_download_image_finished(&self, _image_url: Option<&CefString>, _http_status_code: ::std::os::raw::c_int, image: Option<&mut Image>) {
                let png = image.and_then(|image| image.as_png(1.0, 1, None, None));
                let Some(png) = png.filter(|png| png.size() > 0 && png.size() <= MAX_ICON) else { return };
                let mut bytes = vec![0; png.size()];
                let read = png.data(Some(&mut bytes), 0);
                bytes.truncate(read);
                if let Some(answer) = self.answer.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    let _ = answer.send(bytes);
                }
            }
        }
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let href = href.to_owned();
    webview.with_cef_webview(move |webview| {
        let Some(host) = webview.browser().host() else { return };
        let mut done = Downloaded::new(Arc::new(Mutex::new(Some(tx))));
        host.download_image(Some(&CefString::from(href.as_str())), 1, 32, 0, Some(&mut done));
    }).ok()?;
    let bytes = rx.recv_timeout(ANSWER_TIMEOUT).ok().filter(|bytes| !bytes.is_empty())?;
    Some(format!("data:image/png;base64,{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)))
}

/// De onde vem uma aba nova.
enum Origin {
    User,
    /// Um agent, pelo plugin: fica atrás da que o usuário vê.
    Agent,
    /// Uma página que abriu outra janela. A aba nova segue a dela: na frente ou atrás, e com as mesmas tarefas.
    Page(String),
}

/// Abre uma aba. Espera a thread principal: não chame dela.
fn open(app: &AppHandle, url: Option<Url>, from: Origin) -> Result<String, String> {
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
    let (popups, titles, loads) = ((app.clone(), id.clone()), (app.clone(), id.clone()), (app.clone(), id.clone()));
    let builder = WebviewBuilder::new(format!("browser-{id}"), blank)
        // Uma pasta própria dentro do cache do CEF: outro perfil.
        .data_directory("browser".into())
        .focused(false)
        .position(HIDDEN_AT)
        .size(HIDDEN_SIZE)
        // Sem isto, o Tauri avisa cada arrasto com um pedido que sai pela própria página, e o site o recebe.
        .disable_drag_drop_handler()
        .initialization_script(RESTORE)
        // Nem num quadro: a interface do app não aparece dentro de um site.
        .on_web_resource_request(|_, response| {
            *response.status_mut() = tauri::http::StatusCode::FORBIDDEN;
            *response.body_mut() = Vec::new().into();
        })
        .on_navigation(may_open)
        .on_new_window(move |url, _| {
            // Uma janela nova vira uma aba. Noutra thread, porque abrir espera por esta.
            let (app, opener) = popups.clone();
            std::thread::spawn(move || {
                if may_open(&url) && let Err(e) = open(&app, Some(url), Origin::Page(opener)) {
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
            app.state::<Browser>().update(id, |tab| {
                tab.loading = loading;
                tab.site.visit += u64::from(loading);
            });
            changed(app);
            if !loading {
                // Noutra thread: a resposta da página chega por esta.
                let (app, id) = (app.clone(), id.clone());
                std::thread::spawn(move || fetch_icon(&app, &id));
            }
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
        let opener = match &from {
            Origin::Page(opener) => inner.tabs.iter_mut().find(|tab| tab.id == *opener),
            Origin::User | Origin::Agent => None,
        };
        // A tarefa cujo clique abriu a janela continua nela, como continuaria num navegador.
        let (behind, agent, tasks) = match (&from, opener) {
            (Origin::Page(_), Some(opener)) => (Some(opener.id.clone()), opener.agent, std::mem::take(&mut opener.tasks)),
            _ => (None, matches!(from, Origin::Agent), Vec::new()),
        };
        let front = match &from {
            Origin::User => true,
            Origin::Agent => inner.active.is_none(),
            // Se a que a abriu já fechou, ela não passa à frente da que o usuário vê.
            Origin::Page(_) => inner.active.is_none() || behind == inner.active,
        };
        inner.tabs.push(Tab {
            id: id.clone(), webview: webview.clone(), title: String::new(), loading: false, listeners, tasks, agent, site: Site::default(), device: None, sized: None,
        });
        if front {
            inner.active = Some(id.clone());
        }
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
    browser.tabs(true)
}

/// `None`: o painel saiu da tela, ou algo da UI passou por cima dele.
#[tauri::command(async)]
pub fn browser_place(browser: tauri::State<'_, Browser>, place: Option<Place>) {
    let place = place.filter(|p| p.width > 0 && p.height > 0);
    if std::mem::replace(&mut browser.lock().place, place) != place {
        browser.layout();
    }
}

/// A UI recebeu um clique ou o foco: a página dela pode ter ido para trás.
#[tauri::command(async)]
pub fn browser_raise(browser: tauri::State<'_, Browser>) {
    browser.raise();
}

/// As DevTools do Chromium para a aba, numa janela própria. O que o agent faz pelo servidor continua valendo ao lado delas.
#[tauri::command(async)]
pub fn browser_devtools(browser: tauri::State<'_, Browser>, id: String) -> Result<(), String> {
    use tauri_runtime_cef::cef::{ImplBrowser, ImplBrowserHost};
    let tab = browser.tab(&id).ok_or("essa aba não existe mais")?;
    let shown = tab.webview.with_cef_webview(|webview| {
        if let Some(host) = webview.browser().host() {
            host.show_dev_tools(None, None, None, None);
        }
    });
    shown.map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn browser_open(app: AppHandle, url: Option<String>) -> Result<String, String> {
    let url = url.filter(|url| !url.trim().is_empty()).map(|url| read_url(&url)).transpose()?;
    open(&app, url, Origin::User)
}

#[tauri::command(async)]
pub fn browser_go(app: AppHandle, browser: tauri::State<'_, Browser>, url: Option<String>, action: Option<String>) -> Result<(), String> {
    let url = url.map(|url| read_url(&url)).transpose()?;
    let Some(tab) = browser.active() else {
        return url.map_or(Ok(()), |url| open(&app, Some(url), Origin::User).map(drop));
    };
    let done = match (url, action.as_deref()) {
        (Some(url), _) => tab.webview.navigate(url),
        (None, Some("back")) => tab.webview.go_back(),
        (None, Some("forward")) => tab.webview.go_forward(),
        (None, Some("reload")) => tab.webview.reload(),
        (None, Some("stop")) => tab.webview.with_cef_webview(|webview| tauri_runtime_cef::cef::ImplBrowser::stop_load(&webview.browser())),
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

    #[test]
    fn o_icone_de_uma_pagina_que_ja_saiu_nao_troca_o_da_atual() {
        let icon = |name: &str| Some((format!("https://{name}/favicon.ico"), name.to_owned()));
        let mut site = Site { visit: 2, icon: None };
        assert!(site.keep(2, icon("novo")));
        // A busca da página anterior, lenta, termina depois.
        assert!(!site.keep(1, icon("velho")) && !site.keep(1, None));
        assert_eq!(site.icon, icon("novo"));
    }

    /// A capacidade por janela valeria para as abas, que moram na mesma janela.
    #[test]
    fn a_capacidade_e_so_da_webview_da_ui() {
        let capability: serde_json::Value = serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        assert_eq!(capability["webviews"], serde_json::json!([UI]));
        assert!(capability.get("windows").is_none() && capability.get("remote").is_none());
    }
}
