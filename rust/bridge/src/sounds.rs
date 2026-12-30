#![forbid(unsafe_code)]

mod pulled;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use pulled::render;

use loom_audio_mixer::{Card, Clip, Engine, Pause, Renderer, Session, synth};
use loom_audio_payload::{Limits, Pcm};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const KEPT_BYTES: usize = 24 << 20;
const AT_ONCE_BYTES: usize = 384 << 10;
const MOST_MISSING: usize = 64;
const MOST_MISSED: usize = 1024;
const SHORTEST_WAIT: f64 = 0.001;
const QUIET_FADE: f64 = 0.05;
const BUILTIN: &str = "builtin";
const PROGRAM: &str = "app";

pub type MakeCard = fn(&Arc<Mutex<Renderer>>) -> Box<dyn Card>;

type Key = (String, String);

static CARD: OnceLock<MakeCard> = OnceLock::new();
static SPEAKER: OnceLock<Arc<Speaker>> = OnceLock::new();
static LAST: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Speaker {
    state: Mutex<State>,
    changed: Condvar,
    began: Option<Instant>,
}

struct State {
    engine: Engine,
    bank: Bank,
    rooms: HashMap<u64, Room>,
    builds: HashMap<Key, Vec<Waiter>>,
    worker: Option<mpsc::Sender<(Key, Raw)>>,
}

#[derive(Default)]
struct Room {
    scope: Option<String>,
    missing: HashSet<String>,
    missed: HashSet<String>,
    tickets: HashMap<String, u64>,
    silences: u64,
}

#[derive(Clone, Copy)]
struct Waiter {
    room: u64,
    has_source: bool,
}

struct Ticket {
    speaker: Arc<Speaker>,
    waiter: Waiter,
    key: Key,
    limits: Limits,
    is_at_once: bool,
}

enum Raw {
    Builtin,
    File(Vec<u8>, Limits),
}

struct Entry {
    clip: Weak<Clip>,
    kept: Option<Arc<Clip>>,
    seconds: f64,
    serial: u64,
}

#[derive(Default)]
struct Bank {
    entries: HashMap<Key, Entry>,
    holds: HashMap<String, usize>,
    bytes: usize,
    serial: u64,
}

pub fn set_sound_card(make: MakeCard) {
    let _ = CARD.set(make);
}

pub fn sound_card_lost() {
    if let Some(speaker) = SPEAKER.get() {
        speaker.change(|state| state.engine.card_lost());
    }
}

fn size(clip: &Clip) -> usize {
    clip.frames() * clip.channels() * size_of::<f32>()
}

fn builtin(name: &str) -> Option<&str> {
    let name = name.strip_prefix("builtin:")?;
    synth::NAMES.contains(&name).then_some(name)
}

pub(crate) fn is_builtin(name: &str) -> bool {
    builtin(name).is_some()
}

fn is_long(name: &str) -> bool {
    matches!(builtin(name), Some("music1" | "music2"))
}

fn read(bytes: &[u8], limits: Limits) -> Option<Clip> {
    let sound = Pcm::parse(bytes, limits).ok()?.decode().ok()?;
    let (channels, rate) = (sound.channels.try_into().ok()?, sound.rate.try_into().ok()?);
    Clip::new(sound.samples, channels, rate).ok()
}

impl Raw {
    fn clip(&self, name: &str) -> Option<Arc<Clip>> {
        let clip = match self {
            Self::Builtin => synth::make(builtin(name)?),
            Self::File(bytes, limits) => read(bytes, *limits),
        };
        clip.map(Arc::new)
    }
}

impl Bank {
    fn clip(&self, key: &Key) -> Option<Arc<Clip>> {
        self.entries.get(key)?.clip.upgrade()
    }

    fn hold(&mut self, scope: &str) {
        *self.holds.entry(scope.to_owned()).or_default() += 1;
    }

    fn release(&mut self, scope: &str) {
        let Some(holds) = self.holds.get_mut(scope) else {
            return;
        };
        *holds -= 1;
        if *holds > 0 {
            return;
        }
        self.holds.remove(scope);
        let bytes = &mut self.bytes;
        self.entries.retain(|key, entry| {
            let stays = key.0 != scope;
            if !stays {
                *bytes -= entry.forget();
            }
            stays
        });
    }

    fn store(&mut self, key: &Key, clip: &Arc<Clip>) {
        let is_wanted =
            [BUILTIN, PROGRAM].contains(&key.0.as_str()) || self.holds.contains_key(&key.0);
        if !is_wanted {
            return;
        }
        if let Some(old) = self.entries.get_mut(key) {
            self.bytes -= old.forget();
        }
        let is_small = size(clip) <= KEPT_BYTES;
        while is_small && self.bytes + size(clip) > KEPT_BYTES {
            let kept = self
                .entries
                .values_mut()
                .filter(|entry| entry.kept.is_some());
            let Some(oldest) = kept.min_by_key(|entry| entry.serial) else {
                break;
            };
            self.bytes -= oldest.forget();
        }
        self.serial += 1;
        self.bytes += if is_small { size(clip) } else { 0 };
        let entry = Entry {
            clip: Arc::downgrade(clip),
            kept: is_small.then(|| clip.clone()),
            seconds: clip.frames() as f64 / f64::from(clip.rate()),
            serial: self.serial,
        };
        self.entries.insert(key.clone(), entry);
    }
}

impl Entry {
    fn forget(&mut self) -> usize {
        self.kept.take().map_or(0, |clip| size(&clip))
    }
}

impl Room {
    fn miss(&mut self, name: &str, has_source: bool) {
        let (names, most) = if has_source {
            (&mut self.missing, MOST_MISSING)
        } else {
            (&mut self.missed, MOST_MISSED)
        };
        if names.len() < most {
            names.insert(name.to_owned());
        }
    }
}

impl State {
    fn arrive(&mut self, room: u64, name: &str, clip: Option<&Arc<Clip>>) {
        if self.rooms.contains_key(&room) {
            self.engine.session(room).arrived(name, clip);
        }
    }

    fn finish(&mut self, key: &Key, clip: Option<Arc<Clip>>, waiters: &[Waiter]) {
        let is_open = |waiter: &Waiter| self.rooms.contains_key(&waiter.room);
        if !waiters.iter().any(is_open) {
            return;
        }
        if let Some(clip) = &clip {
            self.bank.store(key, clip);
        }
        for waiter in waiters {
            if clip.is_none()
                && let Some(room) = self.rooms.get_mut(&waiter.room)
            {
                room.miss(&key.1, waiter.has_source);
            }
            self.arrive(waiter.room, &key.1, clip.as_ref());
        }
    }

    fn hold(&mut self, room: u64, scope: &str) {
        let Some(room) = self.rooms.get_mut(&room) else {
            return;
        };
        if room.scope.as_deref() != Some(scope) {
            self.bank.hold(scope);
            if let Some(old) = room.scope.replace(scope.to_owned()) {
                self.bank.release(&old);
            }
        }
    }
}

impl Speaker {
    pub(crate) fn current() -> Arc<Self> {
        #[cfg(test)]
        if let Some(speaker) = tests::own() {
            return speaker;
        }
        let made = || {
            let card = CARD.get().copied().unwrap_or(pulled::card);
            let speaker = Self::new(Some(Instant::now()), Some(card));
            let turning = speaker.clone();
            let thread = thread::Builder::new().name("loom-sound".into());
            let _ = thread.spawn(move || turning.serve());
            speaker
        };
        SPEAKER.get_or_init(made).clone()
    }

    fn new(began: Option<Instant>, card: Option<MakeCard>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                engine: Engine::new(|renderer| card.map(|make| make(renderer))),
                bank: Bank::default(),
                rooms: HashMap::new(),
                builds: HashMap::new(),
                worker: None,
            }),
            changed: Condvar::new(),
            began,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn turn(&self, engine: &mut Engine) -> Option<f64> {
        let now = self.began.map(|began| began.elapsed().as_secs_f64());
        engine.turn(now.unwrap_or(engine.now()))
    }

    fn serve(&self) {
        let mut state = self.lock();
        loop {
            state = match self.turn(&mut state.engine) {
                Some(next) => {
                    let wait = (next - state.engine.now()).max(SHORTEST_WAIT);
                    let wait = Duration::try_from_secs_f64(wait).unwrap_or(Duration::MAX);
                    let woken = self.changed.wait_timeout(state, wait);
                    woken.unwrap_or_else(PoisonError::into_inner).0
                }
                None => {
                    let woken = self.changed.wait(state);
                    woken.unwrap_or_else(PoisonError::into_inner)
                }
            };
        }
    }

    fn change<R>(&self, work: impl FnOnce(&mut State) -> R) -> R {
        let mut state = self.lock();
        self.turn(&mut state.engine);
        let result = work(&mut state);
        drop(state);
        self.changed.notify_one();
        result
    }

    pub(crate) fn open(&self) -> u64 {
        let id = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        self.lock().rooms.insert(id, Room::default());
        id
    }

    pub(crate) fn close(&self, id: u64) {
        let room = self.change(|state| {
            state.engine.close(id);
            let mut room = state.rooms.remove(&id)?;
            if let Some(scope) = room.scope.take() {
                state.bank.release(&scope);
            }
            if state.rooms.is_empty() {
                state.bank = Bank::default();
            }
            Some(room)
        });
        for ticket in room.into_iter().flat_map(|room| room.tickets.into_values()) {
            crate::free(ticket);
        }
    }

    pub(crate) fn with<R>(&self, id: u64, work: impl FnOnce(&mut Session<'_>) -> R) -> R {
        self.change(|state| work(&mut state.engine.session(id)))
    }

    pub(crate) fn silences(&self, id: u64) -> u64 {
        self.lock().rooms.get(&id).map_or(0, |room| room.silences)
    }

    pub(crate) fn refuse(&self, id: u64, name: &str) {
        self.change(|state| state.arrive(id, name, None));
    }

    pub(crate) fn miss_without_a_source(&self, id: u64, name: &str) {
        let key = (PROGRAM.to_owned(), name.to_owned());
        let waiter = Waiter {
            room: id,
            has_source: false,
        };
        self.change(|state| state.finish(&key, None, &[waiter]));
    }

    pub(crate) fn is_missing(&self, id: u64, name: &str, is_served: bool) -> bool {
        let state = self.lock();
        let room = state.rooms.get(&id);
        room.is_some_and(|room| {
            room.missing.contains(name) || !is_served && room.missed.contains(name)
        })
    }

    pub(crate) fn missed_without_a_source<'a>(
        &self,
        id: u64,
        wanted: impl Iterator<Item = &'a String>,
    ) -> HashSet<String> {
        let state = self.lock();
        let Some(room) = state.rooms.get(&id) else {
            return HashSet::new();
        };
        let missed = wanted.filter(|&name| room.missed.contains(name));
        missed.cloned().collect()
    }

    pub(crate) fn forget_missed_without_a_source(&self, id: u64) {
        if let Some(room) = self.lock().rooms.get_mut(&id) {
            room.missed.clear();
        }
    }

    pub(crate) fn make_builtin(self: &Arc<Self>, id: u64, name: &str) {
        let key = (BUILTIN.to_owned(), name.to_owned());
        let waiter = Waiter {
            room: id,
            has_source: true,
        };
        self.build(key, Raw::Builtin, waiter, !is_long(name));
    }

    pub(crate) fn seconds(&self, scope: Option<&str>, name: &str) -> Option<f64> {
        let scope = if is_builtin(name) {
            BUILTIN
        } else {
            scope.unwrap_or(PROGRAM)
        };
        let key = (scope.to_owned(), name.to_owned());
        Some(self.lock().bank.entries.get(&key)?.seconds)
    }

    fn build(self: &Arc<Self>, key: Key, raw: Raw, waiter: Waiter, at_once: bool) {
        let known = self.lock().bank.clip(&key);
        if at_once || known.is_some() {
            let clip = known.or_else(|| raw.clip(&key.1));
            return self.change(|state| state.finish(&key, clip, &[waiter]));
        }
        self.change(|state| {
            if let Some(waiting) = state.builds.get_mut(&key) {
                return waiting.push(waiter);
            }
            state.builds.insert(key.clone(), vec![waiter]);
            let worker = state.worker.get_or_insert_with(|| self.worker());
            if let Err(mpsc::SendError((key, _))) = worker.send((key, raw)) {
                state.builds.remove(&key);
                state.finish(&key, None, &[waiter]);
            }
        });
    }

    fn worker(self: &Arc<Self>) -> mpsc::Sender<(Key, Raw)> {
        let (orders, received) = mpsc::channel::<(Key, Raw)>();
        let speaker = Arc::downgrade(self);
        let thread = thread::Builder::new().name("loom-sound-files".into());
        let _ = thread.spawn(move || {
            for (key, raw) in received {
                let clip = raw.clip(&key.1);
                let Some(speaker) = speaker.upgrade() else {
                    return;
                };
                speaker.change(|state| {
                    let waiters = state.builds.remove(&key).unwrap_or_default();
                    state.finish(&key, clip, &waiters);
                });
            }
        });
        orders
    }

    pub(crate) fn request(
        self: &Arc<Self>,
        id: u64,
        scope: Option<&str>,
        name: &str,
        limits: Limits,
        is_at_once: bool,
    ) -> Option<u64> {
        let key = (scope.unwrap_or(PROGRAM).to_owned(), name.to_owned());
        let waiter = Waiter {
            room: id,
            has_source: scope.is_some(),
        };
        self.change(|state| {
            if let Some(scope) = scope {
                state.hold(id, scope);
            }
            if let Some(clip) = state.bank.clip(&key) {
                state.arrive(id, name, Some(&clip));
                return None;
            }
            if let Some(waiting) = state.builds.get_mut(&key) {
                waiting.push(waiter);
                return None;
            }
            let room = state.rooms.get_mut(&id)?;
            if room.tickets.contains_key(name) {
                return None;
            }
            let speaker = self.clone();
            let ticket = crate::keep(
                |_| 0,
                || {
                    Some(Ticket {
                        speaker,
                        waiter,
                        key,
                        limits,
                        is_at_once,
                    })
                },
            )
            .id;
            room.tickets.insert(name.to_owned(), ticket);
            Some(ticket)
        })
    }

    pub(crate) fn withdraw(&self, id: u64, name: &str, ticket: u64) -> bool {
        let is_open = crate::free(ticket);
        if is_open && let Some(room) = self.lock().rooms.get_mut(&id) {
            room.tickets.remove(name);
        }
        is_open
    }

    fn receive(self: &Arc<Self>, ticket: &Ticket, bytes: &[u8]) {
        let name = &ticket.key.1;
        if let Some(room) = self.lock().rooms.get_mut(&ticket.waiter.room) {
            room.tickets.remove(name);
        }
        if bytes.is_empty() {
            return self.change(|state| state.finish(&ticket.key, None, &[ticket.waiter]));
        }
        let is_small = bytes.len() <= AT_ONCE_BYTES;
        if ticket.is_at_once && !is_small {
            return;
        }
        let key = &ticket.key;
        if is_small {
            let known = self.lock().bank.clip(key);
            let clip = known.or_else(|| read(bytes, ticket.limits).map(Arc::new));
            return self.change(|state| state.finish(key, clip, &[ticket.waiter]));
        }
        let raw = Raw::File(bytes.to_vec(), ticket.limits);
        self.build(key.clone(), raw, ticket.waiter, false);
    }

    pub(crate) fn take_call(&self) -> bool {
        self.lock().engine.take_call()
    }

    pub(crate) fn watch(&self, id: u64, is_allowed: bool, is_visible: bool) -> bool {
        self.change(|state| {
            let Some(room) = state
                .rooms
                .get_mut(&id)
                .filter(|_| state.engine.has_session(id))
            else {
                return false;
            };
            let mut session = state.engine.session(id);
            if !is_allowed && !session.is_idle() {
                room.silences += 1;
                session.stop_all(QUIET_FADE);
                session.stop_song(QUIET_FADE);
            }
            let is_idle = session.is_idle();
            session.pause(Pause::Hidden, !is_visible && !is_idle);
            !is_idle
        })
    }
}

pub(crate) fn deliver(ticket: u64, bytes: &[u8]) -> bool {
    let Some(kept) = crate::find::<Ticket>(ticket) else {
        return false;
    };
    let is_first = crate::free(ticket);
    if is_first {
        kept.speaker.receive(&kept, bytes);
    }
    is_first
}

pub(crate) fn sources(places: &mut [f32]) -> usize {
    let (places, _) = places.as_chunks_mut();
    pulled::offer_lanes(places.len());
    let speaker = SPEAKER.get();
    speaker.map_or(0, |speaker| speaker.lock().engine.sources(places))
}

pub(crate) fn watch(session: u64, is_allowed: bool, is_visible: bool) -> bool {
    Speaker::current().watch(session, is_allowed, is_visible)
}
