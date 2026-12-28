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
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Why a call stopped before it had an answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
/// let limits = Limits::none().with_bytes(1000);
/// assert!(limits.check().is_ok());
/// let first = limits.room(800).unwrap();
/// assert_eq!(limits.room(800).unwrap_err(), Error::Stopped(Stop::Memory));
/// drop(first);
/// assert!(limits.room(800).is_ok());
/// ```
///
/// They also keep up to 16 MB of memory that a long calculation has used, for the next one. Getting it from the
/// system each time can take as long as a product. A copy of the limits starts without any.
#[derive(Default)]
pub struct Limits {
    deadline: Option<Instant>,
    /// The bytes that are allowed, and those that are taken right now.
    memory: Option<(usize, Arc<AtomicUsize>)>,
    interrupt: Option<Interrupt>,
    /// Empty lists of any type, the oldest first, each with its size in bytes.
    kept: Mutex<Vec<(usize, Box<dyn Any + Send>)>>,
}

/// Lists with fewer bytes are not kept, because asking for them takes little time.
const SMALLEST: usize = 1 << 15;
/// All lists that are kept have at most this many bytes together.
const KEPT: usize = 1 << 24;

impl Limits {
    /// No limits.
    #[must_use]
    pub const fn none() -> Limits {
        Limits { deadline: None, memory: None, interrupt: None, kept: Mutex::new(Vec::new()) }
    }

    /// Stop after this many seconds, counted from now.
    ///
    /// ```
    /// use plimsoll_base::Limits;
    /// assert!(Limits::none().with_seconds(0.0).unwrap().check().is_err());
    /// assert!(Limits::none().with_seconds(-1.0).is_err());
    /// ```
    pub fn with_seconds(mut self, seconds: f64) -> Result<Limits> {
        let time = Duration::try_from_secs_f64(seconds)
            .map_err(|_| Error::invalid(format!("{seconds} is no number of seconds")))?;
        // A time that is too far away for the clock is no limit.
        self.deadline = Instant::now().checked_add(time);
        Ok(self)
    }

    /// Stop when large tables together would take more than this many bytes.
    #[must_use]
    pub fn with_bytes(mut self, bytes: usize) -> Limits {
        self.memory = Some((bytes, Arc::new(AtomicUsize::new(0))));
        self
    }

    /// Ask this function now and then, and stop if the answer is yes. The work waits for it.
    #[must_use]
    pub fn with_interrupt(mut self, interrupt: Interrupt) -> Limits {
        self.interrupt = Some(interrupt);
        self
    }

    /// Says whether to go on. This reads the clock, so ask about once in ten microseconds of work.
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
    pub fn room(&self, bytes: usize) -> Result<Room> {
        let Some((allowed, taken)) = &self.memory else { return Ok(Room(None)) };
        let mut now = taken.load(Ordering::Relaxed);
        loop {
            let sum = now.checked_add(bytes).filter(|sum| sum <= allowed);
            let sum = sum.ok_or(Error::Stopped(Stop::Memory))?;
            match taken.compare_exchange_weak(now, sum, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => return Ok(Room(Some((bytes, Arc::clone(taken))))),
                // Another thread was faster. Then its sum is the one to go on from.
                Err(other) => now = other,
            }
        }
    }

    /// An empty list with room for so many things. It counts as taken for as long as it lives, and then its memory is
    /// kept for the next one.
    ///
    /// ```
    /// use plimsoll_base::Limits;
    /// let limits = Limits::none();
    /// let mut list = limits.list(3)?;
    /// list.extend([1, 2, 3]);
    /// assert_eq!(list[1], 2);
    /// # Ok::<(), plimsoll_base::Error>(())
    /// ```
    pub fn list<T: Send + 'static>(&self, count: usize) -> Result<Memory<'_, T>> {
        let bytes = count.saturating_mul(size_of::<T>());
        let room = self.room(bytes)?;
        let mut list = if bytes < SMALLEST { Vec::new() } else { self.find(bytes) };
        list.try_reserve_exact(count).map_err(|_| Error::Stopped(Stop::Memory))?;
        Ok(Memory { list, limits: self, _room: room })
    }

    /// So many zeros.
    ///
    /// ```
    /// assert_eq!(plimsoll_base::Limits::none().zeros(2)?[..], [0, 0]);
    /// # Ok::<(), plimsoll_base::Error>(())
    /// ```
    pub fn zeros(&self, count: usize) -> Result<Memory<'_, u64>> {
        let mut list = self.list(count)?;
        list.resize(count, 0);
        Ok(list)
    }

    /// The smallest list of this type with so many bytes that was kept.
    fn find<T: Send + 'static>(&self, bytes: usize) -> Vec<T> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let fits = kept
            .iter()
            .enumerate()
            .filter(|(_, (size, list))| *size >= bytes && list.is::<Vec<T>>());
        let Some((place, _)) = fits.min_by_key(|(_, (size, _))| *size) else { return Vec::new() };
        kept.remove(place).1.downcast().map_or(Vec::new(), |list| *list)
    }

    fn keep<T: Send + 'static>(&self, list: Vec<T>) {
        let bytes = list.capacity().saturating_mul(size_of::<T>());
        if (SMALLEST..=KEPT).contains(&bytes) {
            let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            while kept.iter().map(|(size, _)| size).sum::<usize>() + bytes > KEPT {
                kept.remove(0);
            }
            kept.push((bytes, Box::new(list)));
        }
    }
}

impl Clone for Limits {
    fn clone(&self) -> Limits {
        Limits {
            deadline: self.deadline,
            memory: self.memory.clone(),
            interrupt: self.interrupt.clone(),
            kept: Mutex::default(),
        }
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

/// Memory that is counted against a limit for as long as this value lives.
#[derive(Debug)]
#[must_use = "the memory only counts as taken while this value lives"]
pub struct Room(Option<(usize, Arc<AtomicUsize>)>);

impl Drop for Room {
    fn drop(&mut self) {
        if let Some((bytes, taken)) = &self.0 {
            taken.fetch_sub(*bytes, Ordering::Relaxed);
        }
    }
}

/// A list whose memory is counted, and kept for the next one. See [`Limits::list`].
#[derive(Debug)]
pub struct Memory<'a, T: Send + 'static> {
    list: Vec<T>,
    limits: &'a Limits,
    _room: Room,
}

impl<T: Send> Deref for Memory<'_, T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        &self.list
    }
}

impl<T: Send> DerefMut for Memory<'_, T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        &mut self.list
    }
}

impl<T: Send> Drop for Memory<'_, T> {
    fn drop(&mut self) {
        self.list.clear();
        self.limits.keep(std::mem::take(&mut self.list));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::thread;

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
        assert!(Limits::none().with_seconds(1e18).unwrap().check().is_ok());
        assert!(Limits::none().with_seconds(f64::NAN).is_err());
    }

    #[test]
    fn memory_is_used_again() {
        let limits = Limits::none().with_bytes(1 << 25);
        let place = limits.zeros(10_000).unwrap().as_ptr();
        // A list of another type, or a longer one, has to be new. The next one fits.
        let other = limits.list::<f64>(10_000).unwrap();
        let longer = limits.list::<u64>(10_001).unwrap();
        assert_eq!(limits.zeros(9_000).unwrap().as_ptr(), place);
        assert!(limits.zeros(9_000).unwrap().iter().all(|&x| x == 0));
        assert!(limits.zeros(1 << 22).is_err());
        drop((other, longer));
        assert_eq!(limits.kept.lock().unwrap().len(), 3);
        // Too many are not kept, and nor are very long and very short ones.
        for _ in 0..3 {
            drop((limits.zeros(1 << 20).unwrap(), limits.zeros(1 << 20).unwrap()));
        }
        drop((limits.zeros(1 << 21).unwrap(), limits.zeros(10).unwrap()));
        let bytes: usize = limits.kept.lock().unwrap().iter().map(|(size, _)| size).sum();
        assert_eq!(bytes, KEPT);
        assert!(limits.clone().kept.lock().unwrap().is_empty());
    }

    #[test]
    fn copies_of_a_limit_count_together() {
        let limits = Limits::none().with_bytes(10);
        let copy = limits.clone();
        let _taken = limits.room(6).unwrap();
        assert!(copy.room(6).is_err());
        assert!(copy.room(usize::MAX).is_err());
        assert!(copy.room(4).is_ok());
    }

    #[test]
    fn threads_that_share_a_limit_lose_no_count() {
        let limits = Limits::none().with_bytes(40_000);
        let take = || (0..10_000).map(|_| limits.room(1).unwrap()).collect::<Vec<_>>();
        let taken = thread::scope(|scope| {
            [(); 4].map(|()| scope.spawn(take)).map(|thread| thread.join().unwrap())
        });
        assert!(limits.room(1).is_err());
        drop(taken);
        assert!(limits.room(40_000).is_ok());
    }
}
