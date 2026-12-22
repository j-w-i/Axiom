//! `axiom schedule`: what starts at a time (decision 0027).

use axiom_proto::{Call, Execution, Schedule, When};

use crate::{Error, USAGE, access};

pub fn call(args: &[&str]) -> Result<Call, Error> {
    let id = |s: &str| s.to_owned();
    Ok(match *args {
        [] => Call::Schedules {},
        ["on", k] => Call::ScheduleTurn { id: id(k), on: true },
        ["off", k] => Call::ScheduleTurn { id: id(k), on: false },
        ["run", k] => Call::ScheduleRun { id: id(k) },
        ["remove", k] => Call::ScheduleRemove { id: id(k) },
        ["add", name, folder, at, a, text, ref rest @ ..] => {
            let folder = std::fs::canonicalize(folder).map_err(|e| format!("{folder}: {e}"))?;
            let mut what = Schedule {
                name: name.into(),
                workspace: folder.display().to_string(),
                execution: Execution::default(),
                access: access(a)?,
                trust: false,
                apart: false,
                text: text.into(),
                when: when(at).ok_or_else(|| {
                    format!("{at}? such as '09:00', 'weekdays 09:00', 'mon,thu 09:00', '2026-12-24 09:00' or 'every 2h'")
                })?,
            };
            let mut rest = rest.iter();
            while let Some(flag) = rest.next() {
                let mut value = || rest.next().map(|v| Some((*v).to_owned())).ok_or(USAGE);
                let x = &mut what.execution;
                match *flag {
                    "--trust" => what.trust = true,
                    "--apart" => what.apart = true,
                    "--account" => x.connection = value()?,
                    "--model" => x.model = value()?,
                    "--effort" => x.effort = value()?,
                    "--harness" => x.harness = value()?.unwrap_or_default(),
                    _ => return Err(USAGE.into()),
                }
            }
            Call::ScheduleSet { id: None, what, on: true }
        }
        _ => return Err(USAGE.into()),
    })
}

/// As a person writes it.
fn when(s: &str) -> Option<When> {
    let words: Vec<&str> = s.split_whitespace().collect();
    match words[..] {
        ["every", n] => {
            let (digits, unit) = n.split_at(n.find(|c: char| !c.is_ascii_digit())?);
            let n: u32 = digits.parse().ok()?;
            let minutes = match unit {
                "m" | "min" => 1,
                "h" => 60,
                "d" => 24 * 60,
                _ => return None,
            };
            Some(When::Every { minutes: n.checked_mul(minutes)? })
        }
        [t] | ["daily", t] => Some(When::Daily { minute: minute(t)?, days: vec![] }),
        ["weekdays", t] => Some(When::Daily { minute: minute(t)?, days: vec![1, 2, 3, 4, 5] }),
        [day, t] if day.starts_with(|c: char| c.is_ascii_digit()) => {
            Some(When::Once { day: day.into(), minute: minute(t)? })
        }
        [days, t] => {
            let days = days.split(',').map(day).collect::<Option<Vec<u8>>>()?;
            Some(When::Daily { minute: minute(t)?, days })
        }
        _ => None,
    }
}

fn minute(s: &str) -> Option<u16> {
    let (h, m) = s.split_once(':')?;
    let part = |s: &str, below: u16| {
        let digits = (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
        s.parse::<u16>().ok().filter(|n| digits && *n < below)
    };
    Some(part(h, 24)? * 60 + part(m, 60).filter(|_| m.len() == 2)?)
}

fn day(s: &str) -> Option<u8> {
    let all = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let at = all.iter().position(|d| s.eq_ignore_ascii_case(d))?;
    u8::try_from(at + 1).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_as_they_are_written() {
        let daily = |minute, days: &[u8]| Some(When::Daily { minute, days: days.into() });
        assert_eq!(when("09:05"), daily(545, &[]));
        assert_eq!(when("daily 0:00"), daily(0, &[]));
        assert_eq!(when("weekdays 23:59"), daily(1439, &[1, 2, 3, 4, 5]));
        assert_eq!(when("Mon,sun 9:00"), daily(540, &[1, 7]));
        let once = When::Once { day: "2026-12-24".into(), minute: 540 };
        assert_eq!(when("2026-12-24 09:00"), Some(once));
        assert_eq!(when("every 90m"), Some(When::Every { minutes: 90 }));
        assert_eq!(when("every 2h"), Some(When::Every { minutes: 120 }));
        assert_eq!(when("every 1d"), Some(When::Every { minutes: 1440 }));
        for bad in [
            "",
            "9",
            "24:00",
            "9:60",
            "9:5",
            "+9:00",
            "mon",
            "monday 9:00",
            "every",
            "every 2",
            "every h",
            "every 2w",
            "every 9999999999h",
            "every 99999999d",
            "mon 9:00 x",
        ] {
            assert_eq!(when(bad), None, "{bad}");
        }
    }
}
