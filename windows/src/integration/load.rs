use nara_core::{lock, log};
use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
    PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{PCWSTR, w};

const EVERY: Duration = Duration::from_secs(2);

/// How much of the processor and of the busiest part of the graphics chip is in use, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usage {
    pub processor: f64,
    /// `None` where Windows does not say.
    pub graphics: Option<f64>,
}

impl Usage {
    pub fn highest(&self) -> f64 {
        self.processor.max(self.graphics.unwrap_or(0.0))
    }
}

/// Measures how hard the PC works, for as long as it lives. A look every two seconds takes less than a millisecond.
pub struct LoadMeter {
    current: Arc<Mutex<Option<Usage>>>,
    /// Dropping it ends the thread. Nobody waits for that, since the first look at the graphics chip can take half a second.
    _alive: Sender<()>,
}

impl LoadMeter {
    pub fn start() -> Self {
        let current = Arc::new(Mutex::new(None));
        let (alive, end) = mpsc::channel();
        let result = Arc::clone(&current);
        let work = move || {
            let graphics = Graphics::open();
            let mut last: Option<Times> = None;
            loop {
                let graphics = graphics.as_ref().and_then(Graphics::read);
                if let Some(now) = Times::now() {
                    if let Some(last) = &last {
                        let processor = now.busy_since(last);
                        *lock(&result) = Some(Usage {
                            processor,
                            graphics,
                        });
                    }
                    last = Some(now);
                }
                if end.recv_timeout(EVERY) != Err(RecvTimeoutError::Timeout) {
                    break;
                }
            }
        };
        let started = thread::Builder::new().name("NaRa load".into()).spawn(work);
        if let Err(error) = started {
            log::warn(format_args!("The load is not measured: {error}"));
        }
        Self {
            current,
            _alive: alive,
        }
    }

    /// `None` until the first two looks can be compared.
    pub fn current(&self) -> Option<Usage> {
        *lock(&self.current)
    }
}

/// How long the processor did what since Windows started.
#[derive(Clone, Copy, Debug)]
pub(super) struct Times {
    pub idle: u64,
    /// For Windows, doing nothing is a part of this.
    pub kernel: u64,
    pub user: u64,
}

impl Times {
    fn now() -> Option<Self> {
        let mut times = [FILETIME::default(); 3];
        let [idle, kernel, user] = &mut times;
        // SAFETY: there is room for all three.
        unsafe { GetSystemTimes(Some(idle), Some(kernel), Some(user)) }.ok()?;
        let [idle, kernel, user] =
            times.map(|t| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime));
        Some(Self { idle, kernel, user })
    }

    pub fn busy_since(&self, last: &Self) -> f64 {
        let idle = self.idle.saturating_sub(last.idle);
        let all = self.kernel.saturating_sub(last.kernel) + self.user.saturating_sub(last.user);
        if all == 0 {
            return 0.0;
        }
        (1.0 - idle as f64 / all as f64).clamp(0.0, 1.0)
    }
}

/// What Task Manager calls "3D". The numbers belong to the performance counters, which are broken on some PCs: then there simply is no
/// value.
struct Graphics {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Drop for Graphics {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, and closed only here.
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl Graphics {
    fn open() -> Option<Self> {
        const ENGINES: PCWSTR = w!(r"\GPU Engine(*engtype_3D)\Utilization Percentage");
        let mut graphics = Self {
            query: PDH_HQUERY::default(),
            counter: PDH_HCOUNTER::default(),
        };
        // SAFETY: there is room for the answers. The names of counters are translated in every Windows; this takes the English ones.
        let result = unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut graphics.query) != 0 {
                std::mem::forget(graphics);
                return None;
            }
            PdhAddEnglishCounterW(graphics.query, ENGINES, 0, &mut graphics.counter)
        };
        if result != 0 {
            log::info(format_args!(
                "The load of the graphics chip is not known (0x{result:X})"
            ));
            return None;
        }
        Some(graphics)
    }

    fn read(&self) -> Option<f64> {
        const MOST_BYTES: u32 = 4 << 20;
        const ITEM: usize = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: the query is open.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        // The names are in the same space, behind the items.
        let mut answer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::new();
        let count = loop {
            let (mut size, mut count) = (u32::try_from(answer.capacity() * ITEM).ok()?, 0);
            let had = size;
            let to = (size > 0).then_some(answer.as_mut_ptr());
            // SAFETY: there is as much room as `size` says.
            let result = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    to,
                )
            };
            if result == 0 {
                break if had == 0 { 0 } else { count as usize };
            }
            // Also the first time, when there is nothing to compare with yet.
            if result != PDH_MORE_DATA || size <= had || size > MOST_BYTES {
                return None;
            }
            // More programs may appear until the next try.
            answer = Vec::with_capacity((size + size / 4) as usize / ITEM + 1);
        };
        // SAFETY: Windows has just filled this many items.
        unsafe { answer.set_len(count) };
        let values = answer.iter().filter_map(|item| {
            let status = item.FmtValue.CStatus;
            // SAFETY: a number was asked for, and the name lies in the space that `answer` owns.
            let (value, name) =
                unsafe { (item.FmtValue.Anonymous.doubleValue, item.szName.to_string()) };
            let is_valid = matches!(status, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA);
            (is_valid && value.is_finite()).then_some((name.ok()?, value))
        });
        busiest(values)
    }
}

/// Windows has one number for each program and engine: `pid_1234_luid_0x00000000_0x0000ABCD_phys_0_eng_0_engtype_3D`. Those of an engine
/// are added up.
pub(super) fn busiest(values: impl Iterator<Item = (String, f64)>) -> Option<f64> {
    let mut engines: HashMap<String, f64> = HashMap::new();
    for (name, value) in values {
        let start = name.find("luid").unwrap_or(0);
        *engines.entry(name[start..].to_owned()).or_default() += value;
    }
    let most = engines.into_values().reduce(f64::max)?;
    Some((most / 100.0).clamp(0.0, 1.0))
}
