//! Data flow. I/O never runs on the GPUI thread. A single WAL writer, a
//! coalescing search reader, and a separate high-priority recall reader keep
//! clipboard bursts and video archiving from blocking the next paste.
use crate::i18n as tr;
use crate::{
    clipboard::Formats,
    model::*,
    native::{self, Target},
    shell::{Listener, Status},
    store::{OpenPlan, Preview, Store},
};
use anyhow::{Context, Result};
use async_channel::Sender;
use crossbeam_channel::{Receiver as Rx, Sender as Tx, bounded, unbounded};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

pub enum Event {
    Open {
        target: Target,
        toggle: bool,
        settings: bool,
    },
    Shell(Status),
    TogglePause,
    Quit,
    Refresh,
    Results(Page),
    Removed(i64, usize),
    EditReady(u64, Result<EditSource>),
    Saved(i64, Result<i64>),
    Prepared(u64, i64, OpenMode, Result<OpenPlan>),
    Launched(u64, Result<bool>),
    Preview(i64, Result<Preview>),
    Frame(i64, Result<MovieFrame>),
    Thumb(i64, Option<Arc<gpui::RenderImage>>),
    Written(u64, PasteMode, Result<crate::clipboard::Publication>),
    PasteFailed(native::PasteFailure),
    Transfer(Result<Option<String>>),
    Notice(String),
}

pub enum Command {
    Star(i64),
    Save(EditChange),
    Remove(Option<i64>, i64),
    Undo(i64),
    Capture(Box<RawClip>, String, i64),
    Settings(Settings),
    Import(PathBuf),
    Stop,
}

struct Request {
    id: i64,
    mode: PasteMode,
    ticket: u64,
    sequence: u32,
}

pub struct MovieFrame {
    pub image: Arc<gpui::RenderImage>,
    pub fraction: f32,
    pub seconds: f32,
}

pub struct Service {
    pub root: PathBuf,
    pub demo: bool,
    pub settings: Settings,
    pub initial: Page,
    pub events: Sender<Event>,
    pub listener: Option<Listener>,
    pub command: Tx<Command>,
    query: Tx<Query>,
    search_interrupt: rusqlite::InterruptHandle,
    priority: Tx<Request>,
    live_recall: Arc<AtomicU64>,
    previews: Tx<(i64, Kind)>,
    seeks: Tx<Option<(i64, f32)>>,
    thumbs: Tx<i64>,
    config: Arc<RwLock<Settings>>,
    writer: Option<thread::JoinHandle<()>>,
    // A demonstration owns a temporary database, never the real history.
    _demo_dir: Option<tempfile::TempDir>,
}

fn emit(tx: &Sender<Event>, event: Event) {
    let _ = tx.try_send(event);
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> Result<thread::JoinHandle<()>> {
    Ok(thread::Builder::new()
        .name(format!("RLPaste {name}"))
        .spawn(f)?)
}

pub(crate) struct Apartment(bool);
impl Apartment {
    pub(crate) fn new() -> Self {
        use windows::Win32::System::WinRT::*;
        Self(unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok())
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                windows::Win32::System::WinRT::RoUninitialize();
            }
        }
    }
}

impl Service {
    pub fn start(
        root: &Path,
        demo_dir: Option<tempfile::TempDir>,
        sample: bool,
    ) -> Result<(Self, async_channel::Receiver<Event>)> {
        Self::start_with_owner(root, demo_dir, sample, 0)
    }

    pub(crate) fn start_with_owner(
        root: &Path,
        demo_dir: Option<tempfile::TempDir>,
        sample: bool,
        mut owner: isize,
    ) -> Result<(Self, async_channel::Receiver<Event>)> {
        let demo = demo_dir.is_some();
        let mut db = Store::open(root).context(tr::open_store())?;
        let settings = db.settings()?;
        settings.language.activate();
        if sample {
            crate::sample::populate(&mut db, root)?;
        }
        let initial = db.page(Query::default())?;
        let (events, rx) = async_channel::unbounded();
        let (capture, wake) = bounded::<()>(1);
        let (command, jobs) = unbounded();
        let (query, queries) = unbounded::<Query>();
        let (priority, requests) = unbounded::<Request>();
        let (previews, detail_requests) = unbounded();
        let (seeks, seek_requests) = unbounded::<Option<(i64, f32)>>();
        let (thumbs, images) = bounded(32);
        let config = Arc::new(RwLock::new(settings.clone()));
        let mut listener = None;
        if !demo {
            let formats = Formats::new()?;
            let win = Listener::start(
                events.clone(),
                capture,
                settings.take_win_v,
                settings.paused,
            )?;
            owner = win.hwnd;
            listener = Some(win);
            let (cmd, tx, prefs) = (command.clone(), events.clone(), config.clone());
            spawn("capture", move || {
                let mut sequence = 0;
                while wake.recv().is_ok() {
                    let settings = prefs.read().unwrap().clone();
                    match formats.capture(&settings, sequence) {
                        Ok(Some((raw, source, n))) => {
                            sequence = n;
                            // Bound memory when the producer is faster than disk.
                            if cmd.len() >= 24 || (cmd.len() >= 3 && raw.bytes() > 16 * MIB) {
                                emit(&tx, Event::Notice(tr::write_busy().into()));
                            } else if cmd
                                .send(Command::Capture(Box::new(raw), source, now()))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Ok(None) => {}
                        Err(e) => emit(&tx, Event::Notice(e.to_string())),
                    }
                }
            })?;
        }
        let (reader, tx) = (Store::reader(root)?, events.clone());
        let search_interrupt = reader.interrupt_search();
        spawn("search", move || {
            while let Ok(mut q) = queries.recv() {
                while let Ok(next) = queries.try_recv() {
                    q = next;
                }
                let mut result = reader.page(q.clone());
                if queries.is_empty()
                    && result.as_ref().is_err_and(|e| {
                        e.downcast_ref::<rusqlite::Error>()
                            .and_then(rusqlite::Error::sqlite_error_code)
                            == Some(rusqlite::ErrorCode::OperationInterrupted)
                    })
                {
                    result = reader.page(q);
                }
                match result {
                    Ok(page) if queries.is_empty() => emit(&tx, Event::Results(page)),
                    Err(e) if queries.is_empty() => {
                        emit(&tx, Event::Notice(format!("{} · {e}", tr::search_failed())))
                    }
                    _ => {}
                }
            }
        })?;
        let (reader, tx) = (Store::reader(root)?, events.clone());
        spawn("thumbnails", move || {
            while let Ok(id) = images.recv() {
                emit(&tx, Event::Thumb(id, reader.thumbnail(id).ok()));
            }
        })?;
        let (reader, tx) = (Store::reader(root)?, events.clone());
        spawn("details", move || {
            let _com = Apartment::new();
            while let Ok(mut job) = detail_requests.recv() {
                while let Ok(next) = detail_requests.try_recv() {
                    job = next;
                }
                let (id, kind) = job;
                let result = reader.preview(id, kind);
                if detail_requests.is_empty() {
                    emit(&tx, Event::Preview(id, result));
                }
            }
        })?;
        let (reader, tx) = (Store::reader(root)?, events.clone());
        spawn("film", move || {
            let _com = Apartment::new();
            let mut session: Option<(i64, crate::store::MovieSession)> = None;
            while let Ok(mut seek) = seek_requests.recv() {
                while let Ok(next) = seek_requests.try_recv() {
                    seek = next;
                }
                let Some((id, fraction)) = seek else {
                    session = None;
                    continue;
                };
                let result = (|| -> Result<MovieFrame> {
                    if session.as_ref().map(|v| v.0) != Some(id) {
                        session = Some((id, reader.open_movie(id)?));
                    }
                    let movie = &session.as_ref().context(tr::no_video())?.1.movie;
                    let image = crate::store::display_image(movie.at(fraction, 768)?);
                    Ok(MovieFrame {
                        image,
                        fraction,
                        seconds: movie.duration(),
                    })
                })();
                if seek_requests.is_empty() {
                    emit(&tx, Event::Frame(id, result));
                }
            }
        })?;
        let (reader, tx) = (Store::reader(root)?, events.clone());
        let formats = (owner != 0).then(Formats::new).transpose()?;
        let live_recall = Arc::new(AtomicU64::new(0));
        let current = live_recall.clone();
        spawn("recall", move || {
            let _com = Apartment::new();
            while let Ok(Request {
                id,
                mode,
                ticket,
                sequence,
            }) = requests.recv()
            {
                if current.load(Ordering::Acquire) != ticket {
                    continue;
                }
                let result = if let Some(formats) = formats.as_ref() {
                    reader.recall(id, mode == PasteMode::Plain).and_then(|raw| {
                        formats.write_if_current(
                            owner,
                            &raw,
                            mode == PasteMode::Plain,
                            sequence,
                            || current.load(Ordering::Acquire) == ticket,
                        )
                    })
                } else {
                    Ok(crate::clipboard::Publication::default())
                };
                emit(&tx, Event::Written(ticket, mode, result));
            }
        })?;
        let (tx, cfg) = (events.clone(), config.clone());
        let writer = spawn("database", move || write_loop(db, jobs, tx, cfg))?;
        Ok((
            Self {
                root: root.to_owned(),
                demo,
                settings,
                initial,
                events,
                listener,
                command,
                query,
                search_interrupt,
                priority,
                live_recall,
                previews,
                seeks,
                thumbs,
                config,
                writer: Some(writer),
                _demo_dir: demo_dir,
            },
            rx,
        ))
    }

    pub fn send(&self, cmd: Command) {
        if let Err(error) = self.command.send(cmd) {
            if let Command::Save(change) = error.0 {
                emit(
                    &self.events,
                    Event::Saved(change.id, Err(anyhow::anyhow!(tr::no_db()))),
                );
                return;
            }
            emit(&self.events, Event::Notice(tr::no_db().into()));
        }
    }
    pub fn edit(&self, id: i64, ticket: u64) {
        let root = self.root.clone();
        let events = self.events.clone();
        let worker = spawn("edit", move || {
            let result = Store::reader(&root).and_then(|reader| reader.edit_source(id));
            emit(&events, Event::EditReady(ticket, result));
        });
        if let Err(e) = worker {
            emit(&self.events, Event::EditReady(ticket, Err(e)));
        }
    }

    pub fn prepare_open(&self, id: i64, mode: OpenMode, index: Option<usize>, ticket: u64) {
        let root = self.root.clone();
        let events = self.events.clone();
        let worker = spawn("open", move || {
            let result =
                Store::reader(&root).and_then(|reader| reader.prepare_open(id, mode, index));
            emit(&events, Event::Prepared(ticket, id, mode, result));
        });
        if let Err(e) = worker {
            emit(&self.events, Event::Prepared(ticket, id, mode, Err(e)));
        }
    }

    pub fn launch(&self, plan: OpenPlan, ticket: u64) {
        if self.demo || cfg!(test) {
            emit(&self.events, Event::Launched(ticket, Ok(false)));
            return;
        }
        let events = self.events.clone();
        let worker = spawn("shell-open", move || {
            use windows::Win32::System::WinRT::*;
            let _com = Apartment(unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.is_ok());
            emit(
                &events,
                Event::Launched(ticket, native::open_external(plan)),
            );
        });
        if let Err(e) = worker {
            emit(&self.events, Event::Launched(ticket, Err(e)));
        }
    }

    pub fn search(&self, q: Query) {
        let _ = self.query.send(q);
        // SQLite can interrupt a running scan. A newer request may already
        // have been dequeued, so the reader retries that last request.
        if !self.query.is_empty() {
            self.search_interrupt.interrupt();
        }
    }
    pub fn preview(&self, id: i64, kind: Kind) {
        let _ = self.previews.send((id, kind));
    }
    pub fn seek(&self, id: i64, fraction: f32) {
        let _ = self.seeks.send(Some((id, fraction)));
    }
    pub fn release_movie(&self) {
        let _ = self.seeks.send(None);
    }
    pub fn recall(&self, id: i64, mode: PasteMode, ticket: u64) {
        let sequence = if self.demo {
            0
        } else {
            crate::clipboard::sequence_number()
        };
        self.recall_at(id, mode, ticket, sequence);
    }
    pub fn recall_at(&self, id: i64, mode: PasteMode, ticket: u64, sequence: u32) {
        self.live_recall.store(ticket, Ordering::Release);
        if self
            .priority
            .send(Request {
                id,
                mode,
                ticket,
                sequence,
            })
            .is_err()
        {
            emit(
                &self.events,
                Event::Written(ticket, mode, Err(anyhow::anyhow!(tr::no_service()))),
            );
        }
    }
    pub fn cancel_recall(&self) {
        self.live_recall.store(0, Ordering::Release);
    }
    pub fn thumbnail(&self, id: i64) -> bool {
        self.thumbs.try_send(id).is_ok()
    }

    pub fn apply(&mut self) {
        self.settings.language.activate();
        *self.config.write().unwrap() = self.settings.clone();
        if let Some(listener) = &self.listener {
            listener.configure(self.settings.take_win_v, self.settings.paused);
        }
        self.send(Command::Settings(self.settings.clone()));
    }
    pub fn transfer(&self, hwnd: isize, export: bool) {
        let root = self.root.clone();
        let jobs = self.command.clone();
        let tx = self.events.clone();
        let worker = spawn("backup", move || {
            use windows::Win32::System::WinRT::*;
            // Explorer's common file dialogs expect a single-threaded apartment.
            let _com = Apartment(unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.is_ok());
            let result = match native::choose_file(hwnd, export) {
                Ok(Some(path)) if export => Store::reader(&root)
                    .and_then(|store| store.export(&path))
                    .map(|()| Some(tr::exported().into())),
                Ok(Some(path)) => {
                    if jobs.send(Command::Import(path)).is_ok() {
                        return;
                    }
                    Err(anyhow::anyhow!(tr::no_db()))
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            emit(&tx, Event::Transfer(result));
        });
        if let Err(error) = worker {
            emit(&self.events, Event::Transfer(Err(error)));
        }
    }

    pub fn shutdown(&mut self) {
        self.cancel_recall();
        self.listener.take();
        self.release_movie();
        if let Some(writer) = self.writer.take() {
            let _ = self.command.send(Command::Stop);
            let _ = writer.join();
        }
    }
}

fn write_loop(
    mut db: Store,
    jobs: Rx<Command>,
    tx: Sender<Event>,
    settings: Arc<RwLock<Settings>>,
) {
    let _com = Apartment::new();
    let mut purge_at: Option<i64> = None;
    loop {
        let result = if let Some(deadline) = purge_at {
            let wait = (deadline - now()).max(0) as u64;
            match jobs.recv_timeout(Duration::from_millis(wait)) {
                Ok(cmd) => cmd,
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                    if let Err(e) = db.purge(now()) {
                        emit(&tx, Event::Notice(e.to_string()));
                    }
                    purge_at = None;
                    continue;
                }
                Err(_) => break,
            }
        } else {
            match jobs.recv() {
                Ok(cmd) => cmd,
                Err(_) => break,
            }
        };
        let change = match result {
            Command::Capture(raw, source, time) => {
                let prefs = settings.read().unwrap().clone();
                db.capture(*raw, &source, time, &prefs)
                    .map(|id| id.is_some())
            }
            Command::Settings(value) => db.save_settings(&value).map(|_| false),
            Command::Save(change) => {
                let id = change.id;
                let result = db.save_edit(change);
                let changed = result.is_ok();
                emit(&tx, Event::Saved(id, result));
                Ok(changed)
            }
            Command::Star(id) => db.star(id).map(|_| true),
            Command::Undo(token) => db.undo(token).map(|_| true),
            Command::Remove(id, token) => {
                purge_at = Some(now() + 6500);
                db.remove(id, token).map(|n| {
                    emit(&tx, Event::Removed(token, n));
                    true
                })
            }
            Command::Import(path) => {
                let result = db.import(&path).map(|n| Some(tr::imported(n)));
                emit(&tx, Event::Transfer(result));
                Ok(true)
            }
            Command::Stop => {
                let _ = db.purge(i64::MAX);
                break;
            }
        };
        match change {
            Ok(true) => emit(&tx, Event::Refresh),
            Err(e) => emit(&tx, Event::Notice(format!("{} · {e}", tr::history()))),
            _ => {}
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_flushes_pending_writes_and_search_keeps_latest_request() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().to_owned();
        let (mut service, rx) = Service::start(&root, Some(temp), false)?;
        service.send(Command::Capture(
            Box::new(RawClip {
                text: "特殊关键词".into(),
                ..Default::default()
            }),
            "Editor".into(),
            now(),
        ));
        assert!(matches!(rx.recv_blocking()?, Event::Refresh));
        for i in 0..120 {
            service.search(Query {
                text: format!("temporary-{i}"),
                ..Default::default()
            });
        }
        service.search(Query {
            text: "关键词".into(),
            ..Default::default()
        });
        loop {
            match rx.recv_blocking()? {
                Event::Results(page) if page.query.text == "关键词" => {
                    assert_eq!(page.rows.len(), 1);
                    break;
                }
                Event::Notice(message) => anyhow::bail!(message),
                _ => {}
            }
        }
        service.settings.close_after_paste = false;
        service.settings.click_action = ClickAction::Copy;
        service.apply();
        service.shutdown();
        assert_eq!(Store::reader(&root)?.settings()?, service.settings);
        Ok(())
    }
}
