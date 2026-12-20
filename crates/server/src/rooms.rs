//! The room registry: the server's map of campaigns' rooms, each loaded once
//! per campaign id through a [`Loader`] and evicted once idle for
//! [`IDLE_GRACE`].

use std::collections::HashMap;
use std::future::Future;
use std::panic;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use protocol::CampaignId;
use tokio::runtime::Handle;
use tokio::sync::OnceCell;
use tokio::task::AbortHandle;
use tokio::{task, time};

use crate::session::SessionError;

/// How the registry loads a campaign's room: an async read of what is stored, then
/// a sync rebuild of the room from it, which the registry runs on a blocking
/// thread.
pub(crate) trait Loader: Send + Sync + 'static {
    /// What [`Loader::read`] fetched for a campaign.
    type Stored: Send + 'static;
    /// A loaded campaign's room.
    type Room: Send + Sync + 'static;

    /// Fetch what is stored for `campaign_id`, or `None` if no such campaign exists.
    fn read(
        &self,
        campaign_id: &CampaignId,
    ) -> impl Future<Output = Result<Option<Self::Stored>, SessionError>> + Send;

    /// Rebuild the room from what [`Loader::read`] fetched. Runs on a blocking
    /// thread, so it may take as long as the replay does.
    fn rebuild(&self, stored: Self::Stored) -> Result<Self::Room, SessionError>;

    /// Whether a load that failed with `error` would fail the same way again.
    /// The registry keeps such a failure and returns it to every later get
    /// without loading; any other failure it forgets, so the next get loads
    /// again.
    fn is_permanent(&self, error: &SessionError) -> bool;
}

/// Why [`RoomRegistry::get_or_load`] returned no room.
#[derive(Debug, Clone)]
pub(crate) enum LoadFailure {
    /// No campaign with that id exists.
    NotFound,
    /// The campaign exists and failed to load, for this reason.
    Failed(Arc<SessionError>),
}

/// How long a room stays loaded after its last connection leaves, so a
/// connection that drops and reconnects inside it finds the room without
/// loading it again.
pub(crate) const IDLE_GRACE: Duration = Duration::from_mins(10);

/// What one campaign's load came to: its room, or why there is none.
type Loaded<R> = Result<Arc<R>, LoadFailure>;

/// One campaign's entry in the map: a cell its first get fills with the load's
/// result, which every get waiting on it then shares.
struct Entry<R> {
    loaded: OnceCell<Loaded<R>>,
}

impl<R> Entry<R> {
    /// Whether the load failed. Only a permanent failure stays in the map,
    /// and it is never evicted.
    fn failed(&self) -> bool {
        matches!(self.loaded.get(), Some(Err(_)))
    }
}

/// One campaign's place in the map: its entry and the connections counted on it.
struct Slot<R> {
    entry: Arc<Entry<R>>,
    /// The connections registered and not yet left.
    connections: usize,
    /// Bumped by every connection that registers here. An idle timer evicts
    /// only if it is unchanged since the timer started.
    generation: u64,
    /// The idle timer started when the last connection left, if one is
    /// running. A connection that registers aborts it. A timer that has
    /// already woken may be past the abort, which is why it checks
    /// `generation` too.
    idle_timer: Option<AbortHandle>,
}

impl<R> Slot<R> {
    /// A slot for an entry not yet loaded, with no connection counted.
    fn unloaded() -> Self {
        Self {
            entry: Arc::new(Entry {
                loaded: OnceCell::new(),
            }),
            connections: 0,
            generation: 0,
            idle_timer: None,
        }
    }
}

/// The map from each campaign to its slot, shared by the registry, its
/// connections and their idle timers.
type Map<R> = Arc<Mutex<HashMap<CampaignId, Slot<R>>>>;

/// `map`, locked. A panic while it was held left no half-made change, since
/// every change is one insert, remove or count, so a poisoned lock is taken as
/// it stands.
fn lock<R>(map: &Map<R>) -> MutexGuard<'_, HashMap<CampaignId, Slot<R>>> {
    map.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where one entry sits: the map, the campaign it is under, and the entry. A
/// later get may have put another entry under the same campaign, so every change
/// made through a `Place` first checks that the map still holds this one.
struct Place<R> {
    rooms: Map<R>,
    campaign_id: CampaignId,
    entry: Arc<Entry<R>>,
}

impl<R> Clone for Place<R> {
    fn clone(&self) -> Self {
        Self {
            rooms: Arc::clone(&self.rooms),
            campaign_id: self.campaign_id.clone(),
            entry: Arc::clone(&self.entry),
        }
    }
}

impl<R> Place<R> {
    /// This entry's slot in `rooms`, the map locked, if it is still there.
    fn slot<'m>(&self, rooms: &'m mut HashMap<CampaignId, Slot<R>>) -> Option<&'m mut Slot<R>> {
        rooms
            .get_mut(&self.campaign_id)
            .filter(|slot| Arc::ptr_eq(&slot.entry, &self.entry))
    }

    /// Remove this entry from the map if it is still there and `evict` holds
    /// of its slot.
    fn remove_if(&self, evict: impl FnOnce(&Slot<R>) -> bool) {
        let mut rooms = lock(&self.rooms);
        if self.slot(&mut rooms).is_some_and(|slot| evict(slot)) {
            rooms.remove(&self.campaign_id);
        }
    }
}

/// The campaigns' rooms, keyed by [`CampaignId`]. It is the only code that
/// touches the map.
///
/// The map's lock is held only to look an entry up, insert, remove or count
/// one, never across an await, so a load holds up only the gets of its own
/// campaign. What stays in the map:
///
/// - a room, loaded or loading, until it has had no connection for
///   [`IDLE_GRACE`];
/// - a failure the loader calls permanent ([`Loader::is_permanent`]), until
///   the process restarts, so a later get returns it without reading or
///   rebuilding again;
/// - nothing for a missing campaign or any other failure, so the next get loads
///   again.
///
/// A get registers its connection under the same lock an idle timer evicts
/// under, so a get racing the timer either registers first, which keeps the
/// room, or finds the campaign gone and loads it afresh.
pub(crate) struct RoomRegistry<L: Loader> {
    loader: Arc<L>,
    rooms: Map<L::Room>,
}

impl<L: Loader> RoomRegistry<L> {
    /// An empty registry loading through `loader`.
    pub(crate) fn new(loader: L) -> Self {
        Self {
            loader: Arc::new(loader),
            rooms: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// A connection to the room for `campaign_id`, loading it if no get has yet.
    /// Gets of one id that arrive while it loads wait for that load and share
    /// its result.
    ///
    /// The connection is counted from this call, while the load is still in
    /// flight, until the returned [`Connection`] drops, or until this future
    /// does or the load fails.
    ///
    /// If this future is dropped while it runs the load, a rebuild already
    /// started runs on to its end on its blocking thread and its result is
    /// dropped, and a get still waiting starts a load of its own. The room
    /// comes out the same, at the cost of rebuilding it twice.
    ///
    /// # Errors
    ///
    /// [`LoadFailure::NotFound`] if no such campaign exists, or
    /// [`LoadFailure::Failed`] with the error the load failed with.
    pub(crate) async fn get_or_load(
        &self,
        campaign_id: &CampaignId,
    ) -> Result<Connection<L::Room>, LoadFailure> {
        let registration = self.register(campaign_id);
        let place = &registration.0;
        let room = place
            .entry
            .loaded
            .get_or_init(|| self.load_into(place))
            .await
            .clone()?;
        Ok(Connection {
            room,
            _registration: registration,
        })
    }

    /// Delete `campaign_id`, which has no room to delete it under, through
    /// `delete`, holding the campaign's place in the map while `delete` runs: a
    /// get that arrives meanwhile waits for it. If `delete` deletes the
    /// campaign's rows, those gets, and every later one, find no campaign. If it
    /// fails, the campaign is loaded again, and they get what that load gets.
    ///
    /// Whatever the map held for the campaign, a cached failure included, is
    /// replaced. A get that started its load first runs it to the end; the
    /// delete then replaces what it loaded.
    ///
    /// # Errors
    ///
    /// The error `delete` failed with.
    pub(crate) async fn delete_with<E>(
        &self,
        campaign_id: &CampaignId,
        delete: impl Future<Output = Result<(), E>>,
    ) -> Result<(), E> {
        let mut delete = Some(delete);
        loop {
            let registration = self.register_afresh(campaign_id);
            let place = &registration.0;
            let mut deleted = None;
            let (delete, deleted_out) = (&mut delete, &mut deleted);
            place
                .entry
                .loaded
                .get_or_init(|| async move {
                    let result = delete.take().expect("the delete runs once").await;
                    let loaded = if result.is_ok() {
                        place.remove_if(|_| true);
                        Err(LoadFailure::NotFound)
                    } else {
                        self.load_into(place).await
                    };
                    *deleted_out = Some(result);
                    loaded
                })
                .await;
            // `None` if a get registered on the new entry and began its load
            // before this delete could; the delete is still to run.
            if let Some(result) = deleted {
                return result;
            }
        }
    }

    /// Take `campaign_id`'s entry out of the map, whatever it holds: a room, or a
    /// cached failure. The next get loads the campaign afresh. For a campaign whose
    /// rows were deleted, that load finds no campaign.
    ///
    /// A connection still holding the forgotten room keeps it until it
    /// drops, and its leaving then changes nothing in the map.
    pub(crate) fn forget(&self, campaign_id: &CampaignId) {
        if let Some(slot) = lock(&self.rooms).remove(campaign_id) {
            if let Some(timer) = slot.idle_timer {
                timer.abort();
            }
        }
    }

    /// Count a connection on `campaign_id`'s entry, putting one in the map if
    /// there is none, and abort the entry's idle timer.
    fn register(&self, campaign_id: &CampaignId) -> Registration<L::Room> {
        let mut rooms = lock(&self.rooms);
        let slot = rooms
            .entry(campaign_id.clone())
            .or_insert_with(Slot::unloaded);
        Self::count_on(&self.rooms, campaign_id, slot)
    }

    /// Put a new, unloaded entry in the map for `campaign_id` in place of
    /// whatever it held, and count a connection on it.
    fn register_afresh(&self, campaign_id: &CampaignId) -> Registration<L::Room> {
        let mut rooms = lock(&self.rooms);
        if let Some(timer) = rooms
            .insert(campaign_id.clone(), Slot::unloaded())
            .and_then(|replaced| replaced.idle_timer)
        {
            timer.abort();
        }
        let slot = rooms.get_mut(campaign_id).expect("inserted above");
        Self::count_on(&self.rooms, campaign_id, slot)
    }

    /// Count a connection on `slot`, `campaign_id`'s in `rooms`, and abort its
    /// idle timer.
    fn count_on(
        rooms: &Map<L::Room>,
        campaign_id: &CampaignId,
        slot: &mut Slot<L::Room>,
    ) -> Registration<L::Room> {
        slot.connections += 1;
        slot.generation += 1;
        if let Some(timer) = slot.idle_timer.take() {
            timer.abort();
        }
        Registration(Place {
            rooms: Arc::clone(rooms),
            campaign_id: campaign_id.clone(),
            entry: Arc::clone(&slot.entry),
        })
    }

    /// Load the campaign at `place` into its entry: the load's result, which the
    /// entry keeps only if it is a room or a failure the loader calls
    /// permanent. Any other result takes the entry out of the map.
    async fn load_into(&self, place: &Place<L::Room>) -> Loaded<L::Room> {
        let loaded = self.load(&place.campaign_id).await;
        let kept = match &loaded {
            Ok(_) => true,
            Err(LoadFailure::NotFound) => false,
            Err(LoadFailure::Failed(err)) => self.loader.is_permanent(err),
        };
        if !kept {
            place.remove_if(|_| true);
        }
        loaded
    }

    /// Read `campaign_id`, then rebuild its room on a blocking thread.
    async fn load(&self, campaign_id: &CampaignId) -> Loaded<L::Room> {
        let stored = match self.loader.read(campaign_id).await {
            Ok(Some(stored)) => stored,
            Ok(None) => return Err(LoadFailure::NotFound),
            Err(err) => return Err(LoadFailure::Failed(Arc::new(err))),
        };
        let loader = Arc::clone(&self.loader);
        task::spawn_blocking(move || {
            loader
                .rebuild(stored)
                .map(Arc::new)
                .map_err(|err| LoadFailure::Failed(Arc::new(err)))
        })
        .await
        .unwrap_or_else(|join| match join.try_into_panic() {
            Ok(payload) => panic::resume_unwind(payload),
            Err(join) => panic!("a room's rebuild was cancelled: {join}"),
        })
    }
}

/// A connection to a loaded room. The room stays in the registry while any
/// connection to it lives; dropping the last one starts the room's
/// [`IDLE_GRACE`].
pub(crate) struct Connection<R: Send + Sync + 'static> {
    room: Arc<R>,
    _registration: Registration<R>,
}

impl<R: Send + Sync + 'static> Connection<R> {
    /// The room this connection is attached to.
    pub(crate) fn room(&self) -> &Arc<R> {
        &self.room
    }
}

/// One connection counted on a campaign's entry, from its get until it drops.
struct Registration<R: Send + Sync + 'static>(Place<R>);

impl<R: Send + Sync + 'static> Drop for Registration<R> {
    /// Leave: uncount this connection, and if it was the entry's last, start
    /// its idle timer, which evicts the entry once [`IDLE_GRACE`] has passed
    /// with no connection registering. An entry already removed, by a failed
    /// load, is left alone, as is a cached failure, which is never evicted.
    fn drop(&mut self) {
        let place = &self.0;
        let mut rooms = lock(&place.rooms);
        let Some(slot) = place.slot(&mut rooms) else {
            return;
        };
        slot.connections -= 1;
        if slot.connections > 0 || slot.entry.failed() {
            return;
        }
        // A registration drops outside a runtime only as the runtime itself
        // shuts down, and the map goes with it.
        let Ok(runtime) = Handle::try_current() else {
            return;
        };
        let generation = slot.generation;
        let timer = place.clone();
        let task = runtime.spawn(async move {
            time::sleep(IDLE_GRACE).await;
            timer.remove_if(|slot| slot.generation == generation && !slot.entry.failed());
        });
        if let Some(superseded) = slot.idle_timer.replace(task.abort_handle()) {
            superseded.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;

    use tokio::sync::{watch, Notify};

    use protocol::GameId;

    use super::*;
    use crate::session::UnresumableReason;

    /// What a test game's read finds.
    enum Read {
        Found,
        Missing,
        Fails,
    }

    /// What a test game's rebuild produces.
    enum Rebuild {
        Room,
        Unresumable,
    }

    /// One game as the [`TestLoader`] serves it, with the number of times each
    /// half ran and the gates a test holds them open on.
    struct TestGame {
        read: Read,
        rebuild: Rebuild,
        /// When set, read waits until the sender sends `true`.
        read_gate: Option<watch::Receiver<bool>>,
        /// When set, rebuild blocks until the sender sends.
        rebuild_gate: Option<Mutex<mpsc::Receiver<()>>>,
        /// Notified once rebuild has started.
        rebuild_started: Arc<Notify>,
        /// Set once the game's rows are deleted: read then finds no game.
        deleted: AtomicBool,
        reads: AtomicUsize,
        rebuilds: AtomicUsize,
    }

    impl TestGame {
        fn new(read: Read, rebuild: Rebuild) -> Self {
            Self {
                read,
                rebuild,
                read_gate: None,
                rebuild_gate: None,
                rebuild_started: Arc::new(Notify::new()),
                deleted: AtomicBool::new(false),
                reads: AtomicUsize::new(0),
                rebuilds: AtomicUsize::new(0),
            }
        }

        fn loads() -> Self {
            Self::new(Read::Found, Rebuild::Room)
        }

        /// Hold read open until the returned sender sends `true`.
        fn read_held(mut self) -> (Self, watch::Sender<bool>) {
            let (tx, rx) = watch::channel(false);
            self.read_gate = Some(rx);
            (self, tx)
        }

        /// Hold rebuild open until the returned sender sends.
        fn rebuild_held(mut self) -> (Self, mpsc::Sender<()>) {
            let (tx, rx) = mpsc::channel();
            self.rebuild_gate = Some(Mutex::new(rx));
            (self, tx)
        }
    }

    /// A room a [`TestLoader`] rebuilt, naming its game.
    #[derive(Debug)]
    struct TestRoom(CampaignId);

    /// A [`Loader`] over a fixed set of [`TestGame`]s. An id it doesn't hold
    /// panics, so every test names the games it gets.
    #[derive(Default)]
    struct TestLoader {
        games: HashMap<CampaignId, Arc<TestGame>>,
    }

    impl TestLoader {
        /// Serve `game` as `id`; the test keeps its own handle to read the
        /// game's run counts.
        fn with(mut self, id: &str, game: &Arc<TestGame>) -> Self {
            self.games.insert(CampaignId::new(id), Arc::clone(game));
            self
        }

        fn game(&self, campaign_id: &CampaignId) -> &TestGame {
            self.games
                .get(campaign_id)
                .unwrap_or_else(|| panic!("the test loader holds no {campaign_id:?}"))
        }
    }

    impl Loader for TestLoader {
        type Stored = CampaignId;
        type Room = TestRoom;

        async fn read(&self, campaign_id: &CampaignId) -> Result<Option<CampaignId>, SessionError> {
            let game = self.game(campaign_id);
            game.reads.fetch_add(1, Ordering::SeqCst);
            if let Some(gate) = &game.read_gate {
                gate.clone()
                    .wait_for(|open| *open)
                    .await
                    .expect("gate sender held");
            }
            if game.deleted.load(Ordering::SeqCst) {
                return Ok(None);
            }
            match game.read {
                Read::Found => Ok(Some(campaign_id.clone())),
                Read::Missing => Ok(None),
                Read::Fails => Err(SessionError::Db(sqlx::Error::PoolTimedOut)),
            }
        }

        fn rebuild(&self, campaign_id: CampaignId) -> Result<TestRoom, SessionError> {
            let game = self.game(&campaign_id);
            game.rebuilds.fetch_add(1, Ordering::SeqCst);
            game.rebuild_started.notify_one();
            if let Some(gate) = &game.rebuild_gate {
                gate.lock()
                    .expect("gate lock")
                    .recv()
                    .expect("gate sender held");
            }
            match game.rebuild {
                Rebuild::Room => Ok(TestRoom(campaign_id)),
                Rebuild::Unresumable => Err(SessionError::Unresumable {
                    game_id: GameId::new(campaign_id.as_str()),
                    reason: Box::new(UnresumableReason::Version { found: 0 }),
                }),
            }
        }

        fn is_permanent(&self, error: &SessionError) -> bool {
            matches!(error, SessionError::Unresumable { .. })
        }
    }

    /// A registry serving `game` as its one game, and that game's id.
    fn registry_for(game: &Arc<TestGame>) -> (RoomRegistry<TestLoader>, CampaignId) {
        let registry = RoomRegistry::new(TestLoader::default().with("g", game));
        (registry, CampaignId::new("g"))
    }

    /// How many times `game`'s read and rebuild ran.
    fn runs(game: &TestGame) -> (usize, usize) {
        (
            game.reads.load(Ordering::SeqCst),
            game.rebuilds.load(Ordering::SeqCst),
        )
    }

    #[tokio::test]
    async fn a_missing_game_leaves_no_entry() {
        let game = Arc::new(TestGame::new(Read::Missing, Rebuild::Room));
        let (registry, id) = registry_for(&game);

        assert!(matches!(
            registry.get_or_load(&id).await,
            Err(LoadFailure::NotFound)
        ));
        assert!(matches!(
            registry.get_or_load(&id).await,
            Err(LoadFailure::NotFound)
        ));

        assert_eq!(runs(&game), (2, 0), "the second get read again");
    }

    #[tokio::test]
    async fn the_same_game_loads_once() {
        let (game, open_read) = TestGame::loads().read_held();
        let game = Arc::new(game);
        let (registry, id) = registry_for(&game);

        // `join!` polls its futures in order, so both gets have reached the
        // held read, or the cell waiting on it, before the third opens it.
        let (first, second, ()) = tokio::join!(
            registry.get_or_load(&id),
            registry.get_or_load(&id),
            async {
                open_read.send_replace(true);
            },
        );

        let (first, second) = (first.expect("a room"), second.expect("a room"));
        assert!(
            Arc::ptr_eq(first.room(), second.room()),
            "both gets got the one room"
        );
        assert_eq!(first.room().0, id);
        assert_eq!(runs(&game), (1, 1));
    }

    /// Whether `loaded` is the failure an unresumable game loads with.
    fn is_unresumable(loaded: &Result<Connection<TestRoom>, LoadFailure>) -> bool {
        matches!(loaded, Err(LoadFailure::Failed(err)) if matches!(**err, SessionError::Unresumable { .. }))
    }

    #[tokio::test]
    async fn an_unresumable_result_is_cached() {
        let game = Arc::new(TestGame::new(Read::Found, Rebuild::Unresumable));
        let (registry, id) = registry_for(&game);

        assert!(is_unresumable(&registry.get_or_load(&id).await));
        assert!(is_unresumable(&registry.get_or_load(&id).await));

        assert_eq!(
            runs(&game),
            (1, 1),
            "the second get neither read nor rebuilt"
        );
    }

    #[tokio::test]
    async fn a_database_error_is_not_cached() {
        let game = Arc::new(TestGame::new(Read::Fails, Rebuild::Room));
        let (registry, id) = registry_for(&game);

        for _ in 0..2 {
            assert!(matches!(
                registry.get_or_load(&id).await,
                Err(LoadFailure::Failed(err)) if matches!(*err, SessionError::Db(_))
            ));
        }

        assert_eq!(runs(&game), (2, 0), "the second get read again");
    }

    /// A regression here hangs rather than fails: were b's get to wait on a's
    /// load, nothing would release a's rebuild, since only b's side sends the
    /// release. A timeout can't turn that into a failure, because the hang
    /// may be the runtime's one worker itself blocked, in a's rebuild or on a
    /// lock a's load holds, and then no timer gets to fire.
    #[tokio::test]
    async fn different_games_dont_wait_on_each_other() {
        let (a, release_a) = TestGame::loads().rebuild_held();
        let (a, b) = (Arc::new(a), Arc::new(TestGame::loads()));
        let registry = RoomRegistry::new(TestLoader::default().with("a", &a).with("b", &b));

        let (a_id, b_id) = (CampaignId::new("a"), CampaignId::new("b"));

        let (a_room, ()) = tokio::join!(registry.get_or_load(&a_id), async {
            let b_room = registry.get_or_load(&b_id).await;
            assert_eq!(b_room.expect("b's room").room().0, b_id);
            release_a.send(()).expect("a's rebuild is still held open");
        });

        assert_eq!(a_room.expect("a's room").room().0, a_id);
    }

    /// A regression here hangs rather than fails: a rebuild run on the
    /// runtime's one worker blocks it, so the unrelated task never runs and
    /// the release is never sent. A timeout can't help, since its timer
    /// needs that same blocked worker to fire.
    #[tokio::test(flavor = "current_thread")]
    async fn a_rebuild_doesnt_block_the_runtime() {
        let (game, release) = TestGame::loads().rebuild_held();
        let game = Arc::new(game);
        let started = Arc::clone(&game.rebuild_started);
        let (registry, id) = registry_for(&game);
        let registry = Arc::new(registry);

        let get = tokio::spawn({
            let registry = Arc::clone(&registry);
            let id = id.clone();
            async move { registry.get_or_load(&id).await }
        });
        started.notified().await;
        // The runtime's one worker runs this task while the rebuild is held.
        tokio::spawn(async {})
            .await
            .expect("the unrelated task ran");
        release.send(()).expect("the rebuild is waiting");

        let room = get.await.expect("the get ran").expect("a room");
        assert_eq!(room.room().0, id);
    }

    /// Nine minutes 59 seconds: a second short of [`IDLE_GRACE`].
    const JUST_UNDER_THE_GRACE: Duration = Duration::from_secs(9 * 60 + 59);

    #[tokio::test(start_paused = true)]
    async fn a_room_whose_last_connection_left_survives_just_under_the_grace() {
        let game = Arc::new(TestGame::loads());
        let (registry, id) = registry_for(&game);

        let first = registry.get_or_load(&id).await.expect("a room");
        let room = Arc::clone(first.room());
        drop(first);
        time::sleep(JUST_UNDER_THE_GRACE).await;

        let again = registry.get_or_load(&id).await.expect("a room");
        assert!(Arc::ptr_eq(again.room(), &room), "the same room came back");
        assert_eq!(runs(&game), (1, 1), "the second get didn't load");
    }

    #[tokio::test(start_paused = true)]
    async fn a_room_idle_for_the_grace_is_evicted() {
        let game = Arc::new(TestGame::loads());
        let (registry, id) = registry_for(&game);

        let first = registry.get_or_load(&id).await.expect("a room");
        let room = Arc::clone(first.room());
        drop(first);
        time::sleep(IDLE_GRACE).await;
        // The timer wakes at the same instant as this test; let it run.
        task::yield_now().await;

        let again = registry.get_or_load(&id).await.expect("a room");
        assert!(!Arc::ptr_eq(again.room(), &room), "a fresh room came back");
        assert_eq!(runs(&game), (2, 2), "the second get loaded again");
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_inside_the_grace_cancels_the_eviction() {
        let game = Arc::new(TestGame::loads());
        let (registry, id) = registry_for(&game);

        drop(registry.get_or_load(&id).await.expect("a room"));
        time::sleep(IDLE_GRACE / 2).await;
        let returned = registry.get_or_load(&id).await.expect("a room");
        // Past the first leave's grace, with the returned connection held.
        time::sleep(IDLE_GRACE).await;
        drop(returned);
        // Past where the first leave's timer would have run again, short of
        // the second leave's grace.
        time::sleep(JUST_UNDER_THE_GRACE).await;

        drop(registry.get_or_load(&id).await.expect("a room"));
        assert_eq!(runs(&game), (1, 1), "no get loaded again");
    }

    #[tokio::test(start_paused = true)]
    async fn a_get_racing_the_eviction_gets_a_room_still_in_the_registry() {
        // Each run lets the timer's task a different number of polls before
        // the get, so the get lands before, at or after the eviction.
        let mut loads = Vec::new();
        for yields in 0..4 {
            let game = Arc::new(TestGame::loads());
            let (registry, id) = registry_for(&game);

            drop(registry.get_or_load(&id).await.expect("a room"));
            time::sleep(IDLE_GRACE).await;
            for _ in 0..yields {
                task::yield_now().await;
            }
            let raced = registry.get_or_load(&id).await.expect("a room");

            // A room taken out of the map would make this get load another.
            let after = registry.get_or_load(&id).await.expect("a room");
            assert!(
                Arc::ptr_eq(raced.room(), after.room()),
                "the raced get's room is the registry's ({yields} yields)"
            );
            let (reads, rebuilds) = runs(&game);
            assert!(reads == rebuilds && (1..=2).contains(&reads));
            loads.push(reads);
        }
        assert!(
            loads.contains(&1) && loads.contains(&2),
            "the runs raced both before and after the eviction: {loads:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_waiting_on_the_load_keeps_the_room() {
        let (game, open_read) = TestGame::loads().read_held();
        let game = Arc::new(game);
        let (registry, id) = registry_for(&game);
        let registry = Arc::new(registry);
        let get = || {
            let registry = Arc::clone(&registry);
            let id = id.clone();
            tokio::spawn(async move { registry.get_or_load(&id).await })
        };

        // Two gets wait on the one load, held at its read.
        let keeper = get();
        task::yield_now().await;
        let leaver = get();
        task::yield_now().await;
        assert_eq!(runs(&game), (1, 0), "one load, held at its read");

        // One gives up. The keeper, still waiting, counts, so this leave
        // isn't the last and starts no idle timer. Counted only once it
        // attached, the keeper would leave the count at zero here, and the
        // grace below would evict the room it is loading.
        leaver.abort();
        assert!(matches!(leaver.await, Err(join) if join.is_cancelled()));
        time::sleep(IDLE_GRACE * 2).await;

        open_read.send_replace(true);
        let kept = keeper.await.expect("the get ran").expect("a room");
        let again = registry.get_or_load(&id).await.expect("a room");
        assert!(Arc::ptr_eq(again.room(), kept.room()));
        assert_eq!(runs(&game), (1, 1), "the room was never evicted");
    }

    #[tokio::test(start_paused = true)]
    async fn a_cached_unresumable_result_outlives_the_grace() {
        let game = Arc::new(TestGame::new(Read::Found, Rebuild::Unresumable));
        let (registry, id) = registry_for(&game);

        assert!(is_unresumable(&registry.get_or_load(&id).await));
        time::sleep(IDLE_GRACE * 2).await;

        assert!(is_unresumable(&registry.get_or_load(&id).await));
        assert_eq!(
            runs(&game),
            (1, 1),
            "the second get neither read nor rebuilt"
        );
    }

    /// A delete of `game` through [`RoomRegistry::delete_with`] that waits
    /// until the returned sender sends, then deletes its rows if `deletes`,
    /// and fails otherwise.
    fn held_delete(
        game: &Arc<TestGame>,
        deletes: bool,
    ) -> (impl Future<Output = Result<(), ()>>, watch::Sender<bool>) {
        let (tx, mut rx) = watch::channel(false);
        let game = Arc::clone(game);
        let delete = async move {
            rx.wait_for(|open| *open).await.expect("gate sender held");
            if deletes {
                game.deleted.store(true, Ordering::SeqCst);
                Ok(())
            } else {
                Err(())
            }
        };
        (delete, tx)
    }

    #[tokio::test]
    async fn a_get_during_a_delete_waits_for_it_and_finds_no_game() {
        let game = Arc::new(TestGame::new(Read::Found, Rebuild::Unresumable));
        let (registry, id) = registry_for(&game);
        assert!(is_unresumable(&registry.get_or_load(&id).await));
        let (delete, finish_delete) = held_delete(&game, true);

        // `join!` polls in order, so the get arrives while the delete is held.
        let (deleted, during, ()) = tokio::join!(
            registry.delete_with(&id, delete),
            registry.get_or_load(&id),
            async {
                finish_delete.send_replace(true);
            },
        );

        assert_eq!(deleted, Ok(()));
        assert!(matches!(during, Err(LoadFailure::NotFound)));
        assert!(matches!(
            registry.get_or_load(&id).await,
            Err(LoadFailure::NotFound)
        ));
    }

    #[tokio::test]
    async fn a_get_during_a_failed_delete_finds_the_game_as_it_was() {
        let game = Arc::new(TestGame::new(Read::Found, Rebuild::Unresumable));
        let (registry, id) = registry_for(&game);
        assert!(is_unresumable(&registry.get_or_load(&id).await));
        let (delete, finish_delete) = held_delete(&game, false);

        let (deleted, during, ()) = tokio::join!(
            registry.delete_with(&id, delete),
            registry.get_or_load(&id),
            async {
                finish_delete.send_replace(true);
            },
        );

        assert_eq!(deleted, Err(()));
        assert!(is_unresumable(&during));
        assert!(is_unresumable(&registry.get_or_load(&id).await));
    }
}
