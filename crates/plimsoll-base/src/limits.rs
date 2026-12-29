//! Limits on time and memory, and a way to stop a long call from outside.
//!
//! The work itself asks now and then whether to go on. From Sorrel, crates/sorrel-base/src/limits.rs
//! (Alexios Angel, 2026, LGPL-3.0-or-later), which took the idea from Zorn. Threads were left out, and
//! memory that is used again was added.

use crate::{Error, Result};
use std::any::Any;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Why a call stopped before it had an answer.
///
/// It fills a word, so that [`Error`] consists of whole words. Otherwise each `Result` with a list in it is copied in
/// pieces that a processor has to wait for, which costs about 10 ns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub enum Stop {
    /// It took too long.
    Time,
    /// It would have needed too much memory.
    Memory,
    /// The [`Interrupt`] said so.
    Interrupted,
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Stop::Time => "the time limit was reached",
            Stop::Memory => "the memory limit was reached",
            Stop::Interrupted => "interrupted",
        })
    }
}

/// Tells whether to stop, for a reason that has nothing to do with the work, such as Ctrl-C.
pub type Interrupt = Arc<dyn Fn() -> bool + Send + Sync>;

/// How long a call may take, and how much memory it may use.
///
/// Limits are always an argument. There is no setting that a function could depend on unseen.
///
/// ```
/// use plimsoll_base::{Error, Limits, Stop};
/// let limits = Limits::none().with_bytes(1_000_000);
/// assert!(limits.check().is_ok());
/// let first = limits.room(800_000).unwrap();
/// assert_eq!(limits.room(800_000).unwrap_err(), Error::Stopped(Stop::Memory));
/// drop(first);
/// assert!(limits.room(800_000).is_ok());
/// ```
///
/// They also keep up to 16 MB of memory that a long calculation has used, for the next one. Getting it from the
/// system each time can take as long as a product. It counts, too, but it is given back when something else needs the
/// room.
#[derive(Clone, Default)]
pub struct Limits {
    deadline: Option<Instant>,
    /// The bytes that are allowed, and those that are taken right now.
    memory: Option<(usize, Arc<AtomicUsize>)>,
    interrupt: Option<Interrupt>,
    /// Copies share it. With a limit on memory it is there from the start, because what it holds counts for all of
    /// them. Otherwise it is there from the first long list on.
    kept: OnceLock<Arc<Kept>>,
}

/// Empty lists for later, the oldest first.
#[derive(Debug, Default)]
struct Kept(Mutex<Vec<Old>>);

#[derive(Debug)]
struct Old {
    bytes: usize,
    /// A list of any type.
    list: Box<dyn Any + Send>,
    room: Room,
}

/// Lists with fewer bytes are not kept, because asking for them takes little time.
const SMALLEST: usize = 1 << 15;
/// All lists that are kept have at most this many bytes together.
const KEPT: usize = 1 << 24;

impl Limits {
    /// No limits.
    ///
    /// ```
    /// use plimsoll_base::Limits;
    /// assert!(Limits::none().check().is_ok());
    /// ```
    #[must_use]
    pub const fn none() -> Limits {
        Limits { deadline: None, memory: None, interrupt: None, kept: OnceLock::new() }
    }

    /// Stop after this many seconds, counted from now.
    ///
    /// ```
    /// use plimsoll_base::Limits;
    /// assert!(Limits::none().with_seconds(0.0).unwrap().check().is_err());
    /// assert!(Limits::none().with_seconds(-1.0).is_err());
    /// ```
    pub fn with_seconds(mut self, seconds: f64) -> Result<Limits> {
        if seconds.is_nan() || seconds < 0.0 {
            return Err(Error::invalid(format!("{seconds} is not a valid number of seconds")));
        }
        // A time that is too far away for the clock is no limit.
        let time = Duration::try_from_secs_f64(seconds).ok();
        self.deadline = time.and_then(|time| Instant::now().checked_add(time));
        Ok(self)
    }

    /// Stop when the lists and tables of a call, and what it gives back, would take more than this many bytes together.
    /// Lists of less than 32 KB don't count, because there are only a few at a time.
    ///
    /// ```
    /// use plimsoll_base::{Error, Limits, Stop};
    /// let limits = Limits::none().with_bytes(1_000_000);
    /// assert!(limits.zeros(100_000).is_ok());
    /// assert_eq!(limits.zeros(200_000).err(), Some(Error::Stopped(Stop::Memory)));
    /// ```
    #[must_use]
    pub fn with_bytes(mut self, bytes: usize) -> Limits {
        self.memory = Some((bytes, Arc::new(AtomicUsize::new(0))));
        self.kept = OnceLock::from(Arc::default());
        self
    }

    /// Ask this function now and then, and stop if the answer is yes. The work waits for it.
    ///
    /// ```
    /// use plimsoll_base::{Error, Limits, Stop};
    /// use std::sync::Arc;
    /// use std::sync::atomic::{AtomicBool, Ordering};
    ///
    /// let is_cancelled = Arc::new(AtomicBool::new(false));
    /// let asked = Arc::clone(&is_cancelled);
    /// let limits = Limits::none().with_interrupt(Arc::new(move || asked.load(Ordering::Relaxed)));
    /// assert_eq!(limits.check(), Ok(()));
    /// is_cancelled.store(true, Ordering::Relaxed);
    /// assert_eq!(limits.check(), Err(Error::Stopped(Stop::Interrupted)));
    /// ```
    #[must_use]
    pub fn with_interrupt(mut self, interrupt: Interrupt) -> Limits {
        self.interrupt = Some(interrupt);
        self
    }

    /// Says whether to go on. This reads the clock, so ask about once in ten microseconds of work.
    ///
    /// ```
    /// use plimsoll_base::{Error, Limits, Stop};
    /// let limits = Limits::none().with_seconds(0.0)?;
    /// assert_eq!(limits.check(), Err(Error::Stopped(Stop::Time)));
    /// # plimsoll_base::Result::Ok(())
    /// ```
    #[inline]
    pub fn check(&self) -> Result<()> {
        if self.deadline.is_none() && self.interrupt.is_none() { Ok(()) } else { self.look() }
    }

    fn look(&self) -> Result<()> {
        if self.interrupt.as_ref().is_some_and(|asks| asks()) {
            return Err(Error::Stopped(Stop::Interrupted));
        }
        match self.deadline {
            Some(deadline) if Instant::now() >= deadline => Err(Error::Stopped(Stop::Time)),
            _ => Ok(()),
        }
    }

    /// Asks for memory before a large table is made. It counts as taken until the answer is dropped.
    ///
    /// ```
    /// use plimsoll_base::Limits;
    /// let limits = Limits::none().with_bytes(100_000);
    /// let room = limits.room(60_000)?;
    /// assert!(limits.room(60_000).is_err());
    /// drop(room);
    /// assert!(limits.room(60_000).is_ok());
    /// # plimsoll_base::Result::Ok(())
    /// ```
    #[inline]
    pub fn room(&self, bytes: usize) -> Result<Room> {
        match &self.memory {
            Some((allowed, taken)) if bytes >= SMALLEST => self.take(bytes, *allowed, taken),
            _ => Ok(Room::default()),
        }
    }

    #[inline(never)]
    #[allow(deprecated, reason = "its new name, try_update, is not there in Rust 1.91")]
    fn take(&self, bytes: usize, allowed: usize, taken: &Arc<AtomicUsize>) -> Result<Room> {
        let add = |now: usize| now.checked_add(bytes).filter(|&sum| sum <= allowed);
        while taken.fetch_update(Ordering::Relaxed, Ordering::Relaxed, add).is_err() {
            if !self.kept.get().is_some_and(|kept| kept.drop_oldest()) {
                return Err(Error::Stopped(Stop::Memory));
            }
        }
        Ok(Room(Some(Box::new(Taken { bytes, all: Arc::clone(taken) }))))
    }

    /// An empty list with room for so many things. It counts as taken as long as it lives. If it is long, its memory
    /// is kept for the next one after that.
    ///
    /// ```
    /// use plimsoll_base::Limits;
    /// let limits = Limits::none();
    /// let mut list = limits.list(3)?;
    /// list.extend([1, 2, 3]);
    /// assert_eq!(list[1], 2);
    /// # Ok::<(), plimsoll_base::Error>(())
    /// ```
    #[inline]
    pub fn list<T: Send + 'static>(&self, count: usize) -> Result<Memory<T>> {
        if count.saturating_mul(size_of::<T>()) < SMALLEST {
            return Ok(Memory::from(Vec::with_capacity(count)));
        }
        self.long_list(count)
    }

    #[inline(never)]
    fn long_list<T: Send + 'static>(&self, count: usize) -> Result<Memory<T>> {
        let kept = Arc::clone(self.kept.get_or_init(Arc::default));
        let found = kept.find(count.saturating_mul(size_of::<T>()));
        let (list, room) = found.map_or_else(|| self.plain_list(count), Ok)?;
        Ok(Memory { list, long: Some(Box::new(Long { kept, room })) })
    }

    /// So many zeros.
    ///
    /// ```
    /// assert_eq!(plimsoll_base::Limits::none().zeros(2)?[..], [0, 0]);
    /// # Ok::<(), plimsoll_base::Error>(())
    /// ```
    #[inline]
    pub fn zeros(&self, count: usize) -> Result<Memory<u64>> {
        let mut list = self.list(count)?;
        list.resize(count, 0);
        Ok(list)
    }

    /// An empty list like that of [`Limits::list`], but one whose memory isn't kept for the next, because the caller
    /// gets it as a result, or because it has borrowed things in it. It counts for as long as the second part of the
    /// answer lives.
    ///
    /// ```
    /// use plimsoll_base::Limits;
    /// let limits = Limits::none().with_bytes(1 << 20);
    /// let (result, room) = limits.plain_list::<u64>(1 << 17).unwrap();
    /// assert!(limits.zeros(1 << 17).is_err());
    /// drop(room);
    /// assert!(limits.zeros(1 << 17).is_ok() && result.capacity() == 1 << 17);
    /// ```
    #[inline]
    pub fn plain_list<T>(&self, count: usize) -> Result<(Vec<T>, Room)> {
        let bytes = count.saturating_mul(size_of::<T>());
        if bytes < SMALLEST {
            return Ok((Vec::with_capacity(count), Room::default()));
        }
        let room = self.room(bytes)?;
        let mut list = Vec::new();
        list.try_reserve_exact(count).map_err(|_| Error::Stopped(Stop::Memory))?;
        Ok((list, room))
    }

    /// Makes room for so many more things in the list of a result. They have to fit in now, but don't count afterwards.
    ///
    /// ```
    /// use plimsoll_base::Limits;
    /// let mut result: Vec<u64> = Vec::new();
    /// let limits = Limits::none().with_bytes(1 << 20);
    /// assert!(limits.reserve(&mut result, 1 << 17).is_ok());
    /// assert!(limits.reserve(&mut result, 1 << 18).is_err());
    /// ```
    #[inline]
    pub fn reserve<T>(&self, list: &mut Vec<T>, count: usize) -> Result<()> {
        if count <= list.capacity() - list.len() { Ok(()) } else { self.grow(list, count) }
    }

    #[inline(never)]
    fn grow<T>(&self, list: &mut Vec<T>, count: usize) -> Result<()> {
        drop(self.room(count.saturating_mul(size_of::<T>()))?);
        list.try_reserve_exact(count).map_err(|_| Error::Stopped(Stop::Memory))
    }
}

impl Kept {
    fn lists(&self) -> MutexGuard<'_, Vec<Old>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The smallest list of this type with so many bytes.
    fn find<T: Send + 'static>(&self, bytes: usize) -> Option<(Vec<T>, Room)> {
        let mut lists = self.lists();
        let fits = |old: &Old| old.bytes >= bytes && old.list.is::<Vec<T>>();
        let found = lists.iter().enumerate().filter(|(_, old)| fits(old));
        let (place, _) = found.min_by_key(|(_, old)| old.bytes)?;
        let Old { list, room, .. } = lists.remove(place);
        Some((*list.downcast().ok()?, room))
    }

    fn keep<T: Send + 'static>(&self, list: Vec<T>, room: Room) {
        let bytes = list.capacity().saturating_mul(size_of::<T>());
        if (SMALLEST..=KEPT).contains(&bytes) {
            let mut lists = self.lists();
            while lists.iter().map(|old| old.bytes).sum::<usize>() + bytes > KEPT {
                lists.remove(0);
            }
            lists.push(Old { bytes, list: Box::new(list), room });
        }
    }

    /// Says whether there was one.
    fn drop_oldest(&self) -> bool {
        let mut lists = self.lists();
        let is_there = !lists.is_empty();
        if is_there {
            lists.remove(0);
        }
        is_there
    }
}

impl fmt::Debug for Limits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Limits")
            .field("deadline", &self.deadline)
            .field("bytes", &self.memory.as_ref().map(|(allowed, _)| allowed))
            .finish_non_exhaustive()
    }
}

/// Memory that is counted against a limit for as long as this value lives. Nothing is counted by default.
///
/// This and [`Memory`] are part of every short calculation, too. So all that only long lists need is behind a pointer.
#[derive(Debug, Default)]
#[must_use = "the memory only counts as taken while this value lives"]
pub struct Room(#[expect(dead_code, reason = "it only has to be dropped")] Option<Box<Taken>>);

#[derive(Debug)]
struct Taken {
    bytes: usize,
    /// All that is taken from the same limit.
    all: Arc<AtomicUsize>,
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.all.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

/// A list for work. If it is long, then its memory is counted, and kept for the next one. See [`Limits::list`].
#[derive(Debug)]
pub struct Memory<T: Send + 'static> {
    list: Vec<T>,
    long: Option<Box<Long>>,
}

/// Where the memory of a long list goes back to, and what it takes.
#[derive(Debug)]
struct Long {
    kept: Arc<Kept>,
    room: Room,
}

impl<T: Send> From<Vec<T>> for Memory<T> {
    /// This one isn't counted.
    #[inline]
    fn from(list: Vec<T>) -> Memory<T> {
        Memory { list, long: None }
    }
}

impl<T: Send> Memory<T> {
    /// The list itself, if it is a short one. A long one goes back to where it came from.
    ///
    /// ```
    /// use plimsoll_base::Limits;
    /// assert_eq!(Limits::none().zeros(2)?.into_short(), Some(vec![0, 0]));
    /// assert_eq!(Limits::none().zeros(100_000)?.into_short(), None);
    /// # plimsoll_base::Result::Ok(())
    /// ```
    #[inline]
    #[must_use]
    pub fn into_short(mut self) -> Option<Vec<T>> {
        self.long.is_none().then(|| std::mem::take(&mut self.list))
    }
}

impl<T: Send> Deref for Memory<T> {
    type Target = Vec<T>;
    #[inline]
    fn deref(&self) -> &Vec<T> {
        &self.list
    }
}

impl<T: Send> DerefMut for Memory<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Vec<T> {
        &mut self.list
    }
}

impl<T: Send> Drop for Memory<T> {
    #[inline]
    fn drop(&mut self) {
        if let Some(long) = self.long.take() {
            self.list.clear();
            long.kept.keep(std::mem::take(&mut self.list), long.room);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::{hint, thread};

    #[test]
    fn an_interrupt_stops_the_work() {
        let flag = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&flag);
        let limits = Limits::none().with_interrupt(Arc::new(move || seen.load(Ordering::Relaxed)));
        assert_eq!(limits.check(), Ok(()));
        flag.store(true, Ordering::Relaxed);
        assert_eq!(limits.check(), Err(Error::Stopped(Stop::Interrupted)));
    }

    #[test]
    fn a_time_that_never_comes_is_no_limit() {
        for seconds in [1e18, 1e300, f64::INFINITY] {
            assert!(Limits::none().with_seconds(seconds).unwrap().check().is_ok());
        }
        for seconds in [f64::NAN, -1.0, f64::NEG_INFINITY] {
            assert!(Limits::none().with_seconds(seconds).is_err());
        }
    }

    #[test]
    fn memory_is_used_again() {
        let limits = Limits::none().with_bytes(1 << 25);
        let place = limits.zeros(10_000).unwrap().as_ptr();
        // A list of another type, or a longer one, has to be new. The next one fits, and a copy of the limits gets it.
        let other = limits.list::<f64>(10_000).unwrap();
        let longer = limits.list::<u64>(10_001).unwrap();
        assert_eq!(limits.clone().zeros(9_000).unwrap().as_ptr(), place);
        assert!(limits.zeros(9_000).unwrap().iter().all(|&x| x == 0));
        assert!(limits.zeros(1 << 22).is_err());
        // What was kept had to make room, though that wasn't enough.
        let kept = || limits.kept.get().unwrap().lists();
        assert_eq!(kept().len(), 0);
        drop((other, longer));
        assert_eq!(kept().len(), 2);
        // Too many are not kept, and nor are very long and very short ones.
        for _ in 0..3 {
            drop((limits.zeros(1 << 20).unwrap(), limits.zeros(1 << 20).unwrap()));
        }
        drop((limits.zeros(1 << 21).unwrap(), limits.zeros(10).unwrap()));
        assert_eq!(kept().iter().map(|old| old.bytes).sum::<usize>(), KEPT);
        // They count, but they make room for others.
        let taken = || limits.memory.as_ref().unwrap().1.load(Ordering::Relaxed);
        assert_eq!(taken(), KEPT);
        let _all = limits.room(1 << 25).unwrap();
        assert_eq!((taken(), kept().len()), (1 << 25, 0));
    }

    #[test]
    fn long_lists_count_while_they_live() {
        let limits = Limits::none().with_bytes(SMALLEST + 100);
        let list = limits.list::<u8>(SMALLEST).unwrap();
        assert!(
            limits.list::<u8>(SMALLEST).is_err() && limits.reserve(&mut vec![0], SMALLEST).is_err()
        );
        assert_eq!(limits.list::<u8>(SMALLEST - 1).unwrap().into_short(), Some(Vec::new()));
        assert_eq!(list.into_short(), None);
        let mut result = Vec::<u8>::new();
        limits.reserve(&mut result, SMALLEST).unwrap();
        // It was only looked at, and now there is enough room without asking.
        assert!(limits.room(SMALLEST + 100).is_ok());
        let _all = limits.room(SMALLEST + 100).unwrap();
        limits.reserve(&mut result, SMALLEST).unwrap();
    }

    #[test]
    fn copies_of_a_limit_count_together() {
        let limits = Limits::none().with_bytes(10 * SMALLEST);
        let copy = limits.clone();
        let _taken = limits.room(6 * SMALLEST).unwrap();
        assert!(copy.room(6 * SMALLEST).is_err());
        assert!(copy.room(usize::MAX).is_err());
        assert!(copy.room(4 * SMALLEST).is_ok());
    }

    /// What one copy has kept counts for all of them, so all must be able to free it. That was once wrong for copies
    /// that were made before the first long list.
    #[test]
    fn a_copy_frees_what_another_one_has_kept() {
        let limits = Limits::none().with_bytes(10 * SMALLEST);
        let copy = limits.clone();
        drop(limits.list::<u8>(8 * SMALLEST).unwrap());
        assert!(copy.list::<u8>(9 * SMALLEST).is_ok());
    }

    /// Two threads wait for each other before each step. Otherwise, one of them can be done before the other one starts,
    /// and they never ask at the same moment.
    #[test]
    fn threads_that_share_a_limit_lose_no_count() {
        let limits = Limits::none().with_bytes(40_000 * SMALLEST);
        let steps = AtomicUsize::new(0);
        let step = |i: usize| {
            steps.fetch_add(1, Ordering::Relaxed);
            for tries in 0.. {
                if steps.load(Ordering::Relaxed) >= 2 * (i + 1) {
                    break;
                }
                // Only a loop that stays awake goes on at once. But the other thread may need this processor.
                if tries < 1000 { hint::spin_loop() } else { thread::yield_now() }
            }
            limits.room(SMALLEST).unwrap()
        };
        let take = || (0..20_000).map(step).collect::<Vec<_>>();
        let taken = thread::scope(|scope| {
            [(); 2].map(|()| scope.spawn(take)).map(|thread| thread.join().unwrap())
        });
        assert!(limits.room(SMALLEST).is_err());
        drop(taken);
        assert!(limits.room(40_000 * SMALLEST).is_ok());
    }
}
