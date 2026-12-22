use std::time::Duration;

use crate::cli::CommandLineArgs;
use crate::error::Result;
use crate::kill;
use crate::kill::Victim;
use crate::memory;
use crate::memory::MemoryInfo;

enum MemoryStatus {
    NearTerminal(f32),
    Okay,
}

pub struct Monitor {
    memory_info: MemoryInfo,
    proc_buf: [u8; 50],
    buf: [u8; 100],
    status: MemoryStatus,
    args: CommandLineArgs,
}

impl Monitor {
    /// Determines how much oomf should sleep
    /// This function is essentially a copy of how earlyoom calculates its sleep time
    ///
    /// Credits: https://github.com/rfjakob/earlyoom/blob/dea92ae67997fcb1a0664489c13d49d09d472d40/main.c#L365
    /// MIT Licensed
    pub fn sleep_time_ms(&self) -> Duration {
        // Swap capacity must not delay checks when physical RAM is low.
        Duration::from_millis(match self.memory_info.available_ram_percent {
            0..=10 => 100,
            11..=20 => 200,
            21..=35 => 400,
            _ => 800,
        })
    }

    pub fn new(proc_buf: [u8; 50], mut buf: [u8; 100], args: CommandLineArgs) -> Result<Self> {
        let memory_info = MemoryInfo::new()?;
        let status = if memory_info.available_ram_percent <= 15 {
            MemoryStatus::NearTerminal(memory::pressure::pressure_some_avg10(&mut buf)?)
        } else {
            MemoryStatus::Okay
        };

        Ok(Self {
            memory_info,
            proc_buf,
            buf,
            status,
            args,
        })
    }

    fn memory_is_low(&self) -> bool {
        matches!(self.status, MemoryStatus::NearTerminal(psi)
            if under_pressure(self.memory_info.available_ram_percent,psi,self.args.cutoff_psi))
    }

    fn get_victim(&mut self) -> Result<Victim> {
        kill::choose_victim(&mut self.proc_buf, &mut self.buf, &self.args)
    }

    fn update_memory_stats(&mut self) -> Result<()> {
        self.memory_info = memory::MemoryInfo::new()?;
        self.status = if self.memory_info.available_ram_percent <= 15 {
            let psi = memory::pressure::pressure_some_avg10(&mut self.buf)?;
            MemoryStatus::NearTerminal(psi)
        } else {
            MemoryStatus::Okay
        };
        Ok(())
    }

    fn free_up_memory(&mut self) -> Result<()> {
        let victim = match self.get_victim() {
            Ok(victim) => victim,
            Err(crate::error::Error::ProcessNotFound(_)) => return Ok(()),
            Err(error) => return Err(error),
        };

        // TODO: is this necessary?
        //
        // Check for memory stats again to see if the
        // low-memory situation was solved while
        // we were searching for our victim
        self.update_memory_stats()?;
        if self.memory_is_low() {
            if let Err(e) = kill::kill_and_wait(victim) {
                eprintln!("Could not close selected process: {e:?}");
            }
            // Give reclaim a chance to catch up before choosing another app.
            std::thread::sleep(Duration::from_millis(650));
        }
        Ok(())
    }

    // Use the never type here whenever it reaches stable
    #[allow(unreachable_code)]
    pub fn poll(&mut self) -> Result<()> {
        loop {
            // Update our memory readings
            self.update_memory_stats()?;
            if self.memory_is_low() {
                self.free_up_memory()?;
            }

            // Calculating the adaptive sleep time
            let sleep_time = self.sleep_time_ms();
            if self.args.verbose {
                eprintln!("[adaptive-sleep] {}ms", sleep_time.as_millis());
            }

            std::thread::sleep(sleep_time);
        }
        Ok(())
    }
}

fn under_pressure(available: u8, psi: f32, cutoff: f32) -> bool {
    available <= 15 && psi >= cutoff && psi > 0.
}
#[test]
fn pressure_requires_both_stalls_and_low_headroom() {
    assert!(!under_pressure(20, 50., 10.));
    assert!(!under_pressure(4, 0., 10.));
    assert!(under_pressure(8, 12., 10.));
    assert!(!under_pressure(8, 12., 25.));
}
