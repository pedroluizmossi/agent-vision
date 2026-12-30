//! A gravação de uma aba em GIF: uma conexão própria que captura a página de tempos em tempos, com o ponteiro do agent, e no fim junta tudo.
//!
//! O arquivo fica na pasta de dados do plugin, e só os últimos ficam. O navegador já captura em JPEG, e aqui cada quadro é encolhido e
//! guarda só o retângulo que mudou.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use av_plugin_sdk::Error;
use image::RgbaImage;
use serde_json::{Value, json};
use tungstenite::Message;

use super::cdp::Endpoint;

const INTERVAL: Duration = Duration::from_millis(250);
const MAX_TIME: Duration = Duration::from_secs(120);
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// O lado maior do GIF, e o de quando ele não cabe em [`MAX_BYTES`].
const SIDES: [u32; 3] = [960, 720, 480];
/// Um anexo da conversa vai até 10 MB.
const MAX_BYTES: usize = 9 * 1024 * 1024;
/// Quanto o último quadro fica antes de o GIF recomeçar.
const LAST: Duration = Duration::from_millis(2000);
const KEPT: usize = 20;
const FOLDER: &str = "recordings";

struct Shot {
    at: Duration,
    jpeg: Vec<u8>,
}

pub(super) struct Recorder {
    stop: Arc<AtomicBool>,
    /// `None` só depois de [`Self::finish`].
    worker: Option<JoinHandle<Vec<Shot>>>,
    since: Instant,
    /// Quem pediu foi o usuário, no painel.
    pub(super) panel: bool,
}

/// Uma gravação esquecida para de capturar.
impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(super) struct Recording {
    pub(super) path: PathBuf,
    pub(super) frames: usize,
    pub(super) seconds: f64,
    pub(super) bytes: usize,
}

impl Recorder {
    pub(super) fn start(endpoint: &Endpoint, tab: &str, panel: bool) -> Result<Self, Error> {
        let mut socket = endpoint.socket(&format!("/devtools/page/{tab}"))?;
        let _ = socket.get_ref().set_read_timeout(Some(REPLY_TIMEOUT));
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let worker = move || {
            let since = Instant::now();
            let mut shots: Vec<Shot> = Vec::new();
            let mut id = 0;
            'all: while !stopped.load(Ordering::Relaxed) && since.elapsed() < MAX_TIME {
                let turn = Instant::now();
                id += 1;
                let ask = json!({ "id": id, "method": "Page.captureScreenshot", "params": { "format": "jpeg", "quality": 70 } });
                if socket.send(Message::text(ask.to_string())).is_err() {
                    break;
                }
                loop {
                    let text = match socket.read() {
                        Ok(Message::Text(text)) => text,
                        Ok(Message::Close(_)) => break 'all,
                        Ok(_) => continue,
                        // Uma página ocupada perde quadros, e a gravação segue.
                        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => break,
                        Err(_) => break 'all,
                    };
                    let Ok(reply) = serde_json::from_str::<Value>(&text) else { continue };
                    if reply["id"] != id {
                        continue;
                    }
                    let jpeg = reply["result"]["data"].as_str().and_then(|data| base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data).ok());
                    if let Some(jpeg) = jpeg.filter(|jpeg| shots.last().is_none_or(|last| last.jpeg != *jpeg)) {
                        shots.push(Shot { at: turn.duration_since(since), jpeg });
                    }
                    break;
                }
                thread::sleep(INTERVAL.saturating_sub(turn.elapsed()));
            }
            // O fim da gravação é quando ela parou, e não o último quadro que mudou.
            if let Some(last) = shots.last() {
                let jpeg = last.jpeg.clone();
                shots.push(Shot { at: since.elapsed(), jpeg });
            }
            shots
        };
        let worker = thread::Builder::new().name("browser-recorder".into()).spawn(worker).map_err(|e| Error::new(format!("não deu para gravar: {e}")))?;
        Ok(Self { stop, worker: Some(worker), since: Instant::now(), panel })
    }

    pub(super) fn is_running(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| !worker.is_finished())
    }

    pub(super) fn elapsed(&self) -> Duration {
        self.since.elapsed().min(MAX_TIME)
    }

    /// Para e escreve o GIF. Demora: não segure a vez do navegador.
    pub(super) fn finish(mut self, data_dir: &Path) -> Result<Recording, Error> {
        self.stop.store(true, Ordering::Relaxed);
        let shots = self.worker.take().and_then(|worker| worker.join().ok()).ok_or_else(|| Error::new("a gravação falhou"))?;
        if shots.is_empty() {
            return Err(Error::new("a gravação não pegou nenhum quadro da página"));
        }
        let mut gif = Vec::new();
        for side in SIDES {
            gif = encode(&shots, side)?;
            if gif.len() <= MAX_BYTES {
                break;
            }
        }
        let failed = |e: std::io::Error| Error::new(format!("não deu para guardar a gravação: {e}"));
        let dir = data_dir.join(FOLDER);
        super::make_private(&dir)?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis());
        let path = dir.join(format!("navegador-{stamp}.gif"));
        std::fs::write(&path, &gif).map_err(failed)?;
        forget_old(&dir);
        let seconds = shots.last().map_or(0.0, |last| last.at.as_secs_f64());
        Ok(Recording { path, frames: shots.len(), seconds: (seconds * 10.0).round() / 10.0, bytes: gif.len() })
    }
}

/// Uma gravação guardada, pelo nome que o plugin deu.
pub(super) fn saved(data_dir: &Path, name: &str) -> Option<PathBuf> {
    let number = name.strip_prefix("navegador-")?.strip_suffix(".gif")?;
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| data_dir.join(FOLDER).join(name)).filter(|path| path.is_file())
}

fn forget_old(dir: &Path) {
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|e| e == "gif")).collect();
    names.sort();
    for old in names.iter().rev().skip(KEPT) {
        let _ = std::fs::remove_file(old);
    }
}

fn encode(shots: &[Shot], side: u32) -> Result<Vec<u8>, Error> {
    let failed = |e: String| Error::new(format!("não deu para montar o GIF: {e}"));
    let open = |shot: &Shot| image::load_from_memory_with_format(&shot.jpeg, image::ImageFormat::Jpeg).ok();
    let shots = main_size(shots).ok_or_else(|| failed("nenhum quadro legível".into()))?;
    let first = shots.iter().find_map(open).ok_or_else(|| failed("nenhum quadro legível".into()))?;
    let (page_width, page_height) = shots.iter().filter_map(size_of).max_by_key(|size| shown_for(shots, *size)).unwrap_or((first.width(), first.height()));
    let scale = (f64::from(side) / f64::from(page_width.max(page_height))).min(1.0);
    let fit = |n: u32| ((f64::from(n) * scale).round() as u32).clamp(1, u32::from(u16::MAX));
    let (width, height) = (fit(page_width), fit(page_height));
    let mut out = Vec::new();
    let mut encoder = gif::Encoder::new(&mut out, width as u16, height as u16, &[]).map_err(|e| failed(e.to_string()))?;
    encoder.set_repeat(gif::Repeat::Infinite).map_err(|e| failed(e.to_string()))?;
    let mut before: Option<RgbaImage> = None;
    for (at, shot) in shots.iter().enumerate() {
        let Some(image) = open(shot) else { continue };
        let small = placed(&image.to_rgba8(), width, height);
        let until = shots.get(at + 1).map_or(shot.at + LAST, |next| next.at);
        let delay = (until.saturating_sub(shot.at).as_millis() / 10).clamp(2, 6000) as u16;
        let area = before.as_ref().map_or(Some((0, 0, width, height)), |before| changed(before, &small));
        // Nada mudou além do ruído do JPEG: um ponto só segura o tempo.
        let (x, y, w, h) = area.unwrap_or((0, 0, 1, 1));
        let mut part = image::imageops::crop_imm(before.as_ref().filter(|_| area.is_none()).unwrap_or(&small), x, y, w, h).to_image().into_raw();
        let mut frame = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut part, 15);
        (frame.left, frame.top, frame.delay, frame.dispose) = (x as u16, y as u16, delay, gif::DisposalMethod::Keep);
        encoder.write_frame(&frame).map_err(|e| failed(e.to_string()))?;
        if area.is_some() {
            before = Some(small);
        }
    }
    drop(encoder);
    Ok(out)
}

fn size_of(shot: &Shot) -> Option<(u32, u32)> {
    let reader = image::ImageReader::with_format(std::io::Cursor::new(&shot.jpeg), image::ImageFormat::Jpeg);
    reader.into_dimensions().ok()
}

/// Por quanto tempo a página ficou deste tamanho.
fn shown_for(shots: &[Shot], size: (u32, u32)) -> Duration {
    shots.windows(2).filter(|pair| size_of(&pair[0]) == Some(size)).map(|pair| pair[1].at - pair[0].at).sum()
}

/// A gravação sem o começo de outro tamanho: a página estava fora da tela, atrás do menu em que o usuário mandou gravar.
fn main_size(shots: &[Shot]) -> Option<&[Shot]> {
    const START: Duration = Duration::from_millis(1500);
    let main = shots.iter().filter_map(size_of).max_by_key(|size| shown_for(shots, *size))?;
    let begin = shots.iter().position(|shot| size_of(shot) == Some(main)).filter(|at| shots[*at].at <= START).unwrap_or(0);
    Some(&shots[begin..])
}

/// A página no tamanho do GIF. Uma de outra proporção (o tamanho de tela mudou no meio) entra inteira, com o fundo branco em volta.
fn placed(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    use image::imageops::{FilterType, overlay, resize};
    let scale = (f64::from(width) / f64::from(image.width())).min(f64::from(height) / f64::from(image.height()));
    let fit = |n: u32, max: u32| ((f64::from(n) * scale).round() as u32).clamp(1, max);
    let small = resize(image, fit(image.width(), width), fit(image.height(), height), FilterType::Triangle);
    if small.dimensions() == (width, height) {
        return small;
    }
    let mut page = RgbaImage::from_pixel(width, height, image::Rgba([255; 4]));
    overlay(&mut page, &small, i64::from((width - small.width()) / 2), i64::from((height - small.height()) / 2));
    page
}

/// O retângulo que mudou entre dois quadros, fora o ruído do JPEG.
fn changed(before: &RgbaImage, now: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for ((x, y, a), b) in before.enumerate_pixels().zip(now.pixels()) {
        if a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 12) {
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
        }
    }
    (left <= right).then(|| (left, top, right - left + 1, bottom - top + 1))
}

#[test]
fn o_gif_encolhe_guarda_so_o_que_mudou_e_dura_o_que_a_gravacao_durou() {
    let shot = |at: u64, dot: bool| {
        let mut page = image::RgbImage::from_pixel(960, 500, image::Rgb([250, 250, 250]));
        if dot {
            for (x, y) in (200..240).flat_map(|x| (100..140).map(move |y| (x, y))) {
                page.put_pixel(x, y, image::Rgb([200, 0, 0]));
            }
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80).encode_image(&page).unwrap();
        Shot { at: Duration::from_millis(at), jpeg }
    };
    let gif = encode(&[shot(0, false), shot(500, true), shot(1500, true)], SIDES[2]).unwrap();
    let mut reader = gif::DecodeOptions::new().read_info(gif.as_slice()).unwrap();
    assert_eq!((reader.width(), reader.height()), (480, 250));
    let mut frames = Vec::new();
    while let Some(frame) = reader.read_next_frame().unwrap() {
        frames.push((frame.width, frame.delay));
    }
    assert_eq!(frames.iter().map(|(_, delay)| *delay).collect::<Vec<_>>(), [50, 100, 200]);
    assert!(frames[0].0 == 480 && frames[1].0 < 60 && frames[2].0 == 1, "{frames:?}");
}

#[test]
fn so_o_nome_de_uma_gravacao_abre_um_arquivo() {
    let dir = std::env::temp_dir().join(format!("av-gravacao-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(FOLDER)).unwrap();
    std::fs::write(dir.join(FOLDER).join("navegador-12.gif"), b"x").unwrap();
    assert!(saved(&dir, "navegador-12.gif").is_some());
    for bad in ["navegador-13.gif", "../history.json", "navegador-../x.gif", "navegador-.gif", ""] {
        assert!(saved(&dir, bad).is_none(), "{bad}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_gravacao_tem_o_tamanho_em_que_a_pagina_ficou() {
    let shot = |at: u64, width: u32, height: u32| {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode_image(&image::RgbImage::from_pixel(width, height, image::Rgb([9, 9, 9]))).unwrap();
        Shot { at: Duration::from_millis(at), jpeg }
    };
    let gif = |shots: &[Shot]| {
        let bytes = encode(shots, 480).unwrap();
        let mut reader = gif::DecodeOptions::new().read_info(bytes.as_slice()).unwrap();
        let size = (reader.width(), reader.height());
        let mut frames = 0;
        while reader.read_next_frame().unwrap().is_some() {
            frames += 1;
        }
        (size, frames)
    };
    let menu = [shot(0, 400, 200), shot(300, 100, 200), shot(3000, 100, 200)];
    assert_eq!(gif(&menu), ((100, 200), 2), "o começo atrás do menu sai");
    let resized = [shot(0, 100, 200), shot(5000, 400, 200), shot(6000, 400, 200)];
    assert_eq!(gif(&resized), ((100, 200), 3), "uma mudança no meio fica");
}
