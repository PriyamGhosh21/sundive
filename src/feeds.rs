//! Weather (open-meteo.com) and calendar (an .ics link or file) for the full menu.
//! Nothing is requested until a city or a calendar is set, and nothing is stored.

use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Local, Months, NaiveDate, NaiveDateTime, TimeZone, Utc, Weekday};
use windows::Foundation::Uri;
use windows::Web::Http::Filters::HttpBaseProtocolFilter;
use windows::Web::Http::HttpClient;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::HSTRING;

#[derive(Debug, Clone, PartialEq)]
pub struct Forecast {
    pub label: String,
    pub temp: i32,
    /// Lowest temperature; only days have one.
    pub low: Option<i32>,
    pub code: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    pub city: String,
    pub temp: i32,
    pub code: u8,
    pub high: i32,
    pub low: i32,
    pub hours: Vec<Forecast>,
    pub days: Vec<Forecast>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherState {
    pub data: Option<Weather>,
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// A meeting link on a known service.
    pub join: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CalendarState {
    pub events: Vec<Event>,
    pub failed: bool,
}

/// What to fetch: the city, and the calendar address.
pub struct Feeds {
    tx: Sender<(String, String)>,
    sent: (String, String),
}

impl Feeds {
    pub fn spawn(
        on_weather: impl Fn(Arc<WeatherState>) + Send + 'static,
        on_calendar: impl Fn(Arc<CalendarState>) + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel::<(String, String)>();
        thread::Builder::new()
            .name("dayglass-feeds".into())
            .spawn(move || run(rx, on_weather, on_calendar))
            .ok();
        Self { tx, sent: Default::default() }
    }

    pub fn configure(&mut self, city: &str, calendar: &str) {
        if self.sent.0 != city || self.sent.1 != calendar {
            self.sent = (city.to_string(), calendar.to_string());
            let _ = self.tx.send(self.sent.clone());
        }
    }
}

fn run(
    rx: std::sync::mpsc::Receiver<(String, String)>,
    on_weather: impl Fn(Arc<WeatherState>),
    on_calendar: impl Fn(Arc<CalendarState>),
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let (mut city, mut calendar) = (String::new(), String::new());
    let (mut weather_due, mut calendar_due) = (None::<Instant>, None::<Instant>);
    let mut weather = WeatherState::default();
    let mut events = CalendarState::default();
    loop {
        match rx.recv_timeout(Duration::from_secs(60)) {
            Ok((new_city, new_calendar)) => {
                if new_city != city {
                    city = new_city;
                    weather = WeatherState::default();
                    on_weather(Arc::new(weather.clone()));
                    weather_due = (!city.is_empty()).then(Instant::now);
                }
                if new_calendar != calendar {
                    calendar = new_calendar;
                    events = CalendarState::default();
                    on_calendar(Arc::new(events.clone()));
                    calendar_due = (!calendar.is_empty()).then(Instant::now);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let after = |ok: bool, mins: u64| Instant::now() + Duration::from_secs(if ok { mins * 60 } else { 300 });
        if weather_due.is_some_and(|at| Instant::now() >= at) {
            let fetched = fetch_weather(&city);
            weather_due = Some(after(fetched.is_some(), 30));
            weather.failed = fetched.is_none();
            // A failed refresh keeps the last good reading.
            weather.data = fetched.or(weather.data.take());
            on_weather(Arc::new(weather.clone()));
        }
        if calendar_due.is_some_and(|at| Instant::now() >= at) {
            let now = Local::now().timestamp();
            let fetched = load_calendar(&calendar).map(|text| parse_ics(&text, now - 62 * 86400, now + 120 * 86400));
            calendar_due = Some(after(fetched.is_some(), 10));
            events.failed = fetched.is_none();
            if let Some(list) = fetched {
                events.events = list;
            }
            on_calendar(Arc::new(events.clone()));
        }
    }
}

fn get(url: &str) -> Option<String> {
    // Windows fails to decompress some of these replies, so ask for plain ones.
    let filter = HttpBaseProtocolFilter::new().ok()?;
    filter.SetAutomaticDecompression(false).ok()?;
    let client = HttpClient::Create(&filter).ok()?;
    let _ = client.DefaultRequestHeaders().and_then(|h| h.UserAgent()).and_then(|a| a.TryParseAdd(&HSTRING::from("Sundive/0.1")));
    let uri = Uri::CreateUri(&HSTRING::from(url)).ok()?;
    let text = client.GetStringAsync(&uri).ok()?.join().ok()?.to_string();
    (text.len() <= 8 << 20).then_some(text)
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn fetch_weather(city: &str) -> Option<Weather> {
    let place = get(&format!("https://geocoding-api.open-meteo.com/v1/search?count=1&name={}", encode(city)))?;
    let place: serde_json::Value = serde_json::from_str(&place).ok()?;
    let found = place["results"].get(0)?;
    let (lat, lon) = (found["latitude"].as_f64()?, found["longitude"].as_f64()?);
    let body = get(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code\
         &hourly=temperature_2m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min\
         &forecast_days=5&timezone=auto"
    ))?;
    parse_weather(found["name"].as_str().unwrap_or(city), &body)
}

fn parse_weather(city: &str, body: &str) -> Option<Weather> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let degrees = |x: &serde_json::Value| x.as_f64().map(|t| t.round() as i32);
    let code = |x: &serde_json::Value| x.as_u64().unwrap_or(0).min(255) as u8;
    // Times come in the place's own zone, as "2026-12-25T14:00".
    let now = v["current"]["time"].as_str()?;
    let hour_of = |t: &str| NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M").ok();
    let times = v["hourly"]["time"].as_array()?;
    let first = times.iter().position(|t| t.as_str().is_some_and(|t| t > now))?;
    let hours = (first..times.len().min(first + 4))
        .filter_map(|i| {
            Some(Forecast {
                label: hour_of(times[i].as_str()?)?.format("%-I %p").to_string(),
                temp: degrees(&v["hourly"]["temperature_2m"][i])?,
                low: None,
                code: code(&v["hourly"]["weather_code"][i]),
            })
        })
        .collect();
    let daily = &v["daily"];
    let days: Vec<Forecast> = (0..daily["time"].as_array()?.len())
        .filter_map(|i| {
            let date = NaiveDate::parse_from_str(daily["time"][i].as_str()?, "%Y-%m-%d").ok()?;
            Some(Forecast {
                label: date.format("%a").to_string(),
                temp: degrees(&daily["temperature_2m_max"][i])?,
                low: degrees(&daily["temperature_2m_min"][i]),
                code: code(&daily["weather_code"][i]),
            })
        })
        .collect();
    let today = days.first()?;
    Some(Weather {
        city: city.chars().take(24).collect(),
        temp: degrees(&v["current"]["temperature_2m"])?,
        code: code(&v["current"]["weather_code"]),
        high: today.temp,
        low: today.low.unwrap_or(today.temp),
        hours,
        days: days.into_iter().skip(1).take(4).collect(),
    })
}

/// A short name for a WMO weather code.
pub fn condition(code: u8) -> &'static str {
    match code {
        0 => "Clear",
        1 | 2 => "Partly cloudy",
        3 => "Cloudy",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 | 80..=82 => "Rain",
        71..=77 | 85 | 86 => "Snow",
        95..=99 => "Storm",
        _ => "—",
    }
}

fn load_calendar(source: &str) -> Option<String> {
    let source = source.trim().trim_matches('"');
    if let Some(rest) = source.strip_prefix("webcal://") {
        return get(&format!("https://{rest}"));
    }
    if source.starts_with("https://") {
        return get(source);
    }
    // A plain http address would send the private link unencrypted.
    if source.contains("://") {
        return None;
    }
    let meta = std::fs::metadata(source).ok()?;
    if !meta.is_file() || meta.len() > 8 << 20 {
        return None;
    }
    std::fs::read_to_string(source).ok()
}

/// A moment as written in the file: wall-clock time, and whether that clock is UTC.
#[derive(Clone, Copy)]
struct Stamp {
    at: NaiveDateTime,
    utc: bool,
    all_day: bool,
}

impl Stamp {
    fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.len() == 8 {
            let at = NaiveDate::parse_from_str(value, "%Y%m%d").ok()?.and_hms_opt(0, 0, 0)?;
            return Some(Self { at, utc: false, all_day: true });
        }
        let utc = value.ends_with('Z');
        let at = NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
        Some(Self { at, utc, all_day: false })
    }

    /// Times with a named zone are read as this PC's local time.
    fn timestamp(self, at: NaiveDateTime) -> Option<i64> {
        if self.utc {
            Some(Utc.from_utc_datetime(&at).timestamp())
        } else {
            Local.from_local_datetime(&at).earliest().map(|t: DateTime<Local>| t.timestamp())
        }
    }
}

#[derive(Default)]
struct Raw {
    uid: String,
    title: String,
    start: Option<Stamp>,
    end: Option<Stamp>,
    duration: Option<i64>,
    rule: String,
    skipped: Vec<i64>,
    replaces: Option<i64>,
    cancelled: bool,
    join: Option<String>,
}

fn seconds_in(duration: &str) -> i64 {
    let mut total = 0;
    let mut number = 0i64;
    for c in duration.chars() {
        match c {
            '0'..='9' => number = number.saturating_mul(10).saturating_add(i64::from(c as u8 - b'0')),
            'W' => total += std::mem::take(&mut number) * 7 * 86400,
            'D' => total += std::mem::take(&mut number) * 86400,
            'H' => total += std::mem::take(&mut number) * 3600,
            'M' => total += std::mem::take(&mut number) * 60,
            'S' => total += std::mem::take(&mut number),
            _ => {}
        }
    }
    total
}

fn meeting_link(text: &str) -> Option<String> {
    const HOSTS: [&str; 5] = ["meet.google.com", "zoom.us", "teams.microsoft.com", "teams.live.com", "webex.com"];
    text.match_indices("https://").find_map(|(at, _)| {
        let url: String = text[at..].chars().take_while(|c| !c.is_whitespace() && !"<>\"\\".contains(*c)).take(600).collect();
        let host = url["https://".len()..].split(['/', '?', '#']).next()?.to_ascii_lowercase();
        HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}"))).then_some(url)
    })
}

fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(next) => out.push(next),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

fn raw_events(text: &str) -> Vec<Raw> {
    // Long lines are folded: a leading space continues the previous one.
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_string()),
        }
    }
    let mut out = Vec::new();
    let mut event: Option<Raw> = None;
    // Alarms sit inside events and have their own descriptions.
    let mut nested = 0;
    for line in lines {
        match line.trim_end() {
            "BEGIN:VEVENT" => event = Some(Raw::default()),
            "END:VEVENT" => out.extend(event.take()),
            l if l.starts_with("BEGIN:") && event.is_some() => nested += 1,
            l if l.starts_with("END:") && nested > 0 => nested -= 1,
            l => {
                let (Some(e), Some((head, value))) = (event.as_mut().filter(|_| nested == 0), l.split_once(':')) else { continue };
                // Parameters may hold a quoted colon; the value starts after the last quote.
                let value = if head.matches('"').count() % 2 == 1 {
                    value.split_once("\":").map_or(value, |v| v.1)
                } else {
                    value
                };
                match head.split(';').next().unwrap_or(head) {
                    "UID" => e.uid = value.to_string(),
                    "SUMMARY" => e.title = unescape(value).chars().take(120).collect(),
                    "DTSTART" => e.start = Stamp::parse(value),
                    "DTEND" => e.end = Stamp::parse(value),
                    "DURATION" => e.duration = Some(seconds_in(value)),
                    "RRULE" => e.rule = value.to_string(),
                    "EXDATE" => e.skipped.extend(value.split(',').filter_map(|v| Stamp::parse(v).and_then(|s| s.timestamp(s.at)))),
                    "RECURRENCE-ID" => e.replaces = Stamp::parse(value).and_then(|s| s.timestamp(s.at)),
                    "STATUS" => e.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
                    "LOCATION" | "DESCRIPTION" | "URL" | "X-GOOGLE-CONFERENCE" => {
                        if e.join.is_none() {
                            e.join = meeting_link(&unescape(value));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

fn weekday(code: &str) -> Option<Weekday> {
    Some(match code {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

/// The n-th (or, negative, n-th from last) given weekday of a month.
fn nth_weekday(month_start: NaiveDate, day: Weekday, n: i32) -> Option<NaiveDate> {
    let next = month_start.checked_add_months(Months::new(1))?;
    let all: Vec<NaiveDate> = month_start.iter_days().take_while(|d| *d < next).filter(|d| d.weekday() == day).collect();
    let index = if n > 0 { n - 1 } else { all.len() as i32 + n };
    all.get(usize::try_from(index).ok()?).copied()
}

/// The start times of a repeating event, oldest first, as written in its own clock.
fn occurrences(start: Stamp, rule: &str, to: i64) -> Vec<NaiveDateTime> {
    if rule.is_empty() {
        return vec![start.at];
    }
    let part = |key: &str| rule.split(';').find_map(|p| p.strip_prefix(key).and_then(|v| v.strip_prefix('=')));
    let step = part("INTERVAL").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1).max(1);
    let count = part("COUNT").and_then(|v| v.parse::<usize>().ok()).unwrap_or(usize::MAX);
    let until = part("UNTIL").and_then(Stamp::parse).and_then(|s| {
        // A date-only limit includes that whole day.
        s.timestamp(s.at).map(|t| if s.all_day { t + 86399 } else { t })
    });
    let by_day: Vec<(i32, Weekday)> = part("BYDAY")
        .unwrap_or_default()
        .split(',')
        .filter_map(|d| {
            let split = d.len().checked_sub(2)?;
            Some((d.get(..split)?.parse().unwrap_or(0), weekday(d.get(split..)?)?))
        })
        .collect();
    let (date, time) = (start.at.date(), start.at.time());
    let monday = date - chrono::Days::new(u64::from(date.weekday().num_days_from_monday()));
    let first_of_month = date.with_day(1).unwrap_or(date);
    let mut out = Vec::new();
    for period in 0..20_000u32 {
        let mut dates: Vec<NaiveDate> = match part("FREQ") {
            Some("DAILY") => date.checked_add_days(chrono::Days::new(u64::from(period) * u64::from(step))).into_iter().collect(),
            Some("WEEKLY") => {
                let Some(week) = monday.checked_add_days(chrono::Days::new(u64::from(period) * 7 * u64::from(step))) else { break };
                let days: Vec<Weekday> =
                    if by_day.is_empty() { vec![date.weekday()] } else { by_day.iter().map(|d| d.1).collect() };
                days.into_iter().map(|d| week + chrono::Days::new(u64::from(d.num_days_from_monday()))).collect()
            }
            Some("MONTHLY") => {
                let Some(month) = first_of_month.checked_add_months(Months::new(period.saturating_mul(step))) else { break };
                if by_day.is_empty() {
                    month.with_day(date.day()).into_iter().collect()
                } else {
                    by_day.iter().filter_map(|(n, d)| nth_weekday(month, *d, if *n == 0 { 1 } else { *n })).collect()
                }
            }
            Some("YEARLY") => date.with_year(date.year() + (period * step) as i32).into_iter().collect(),
            _ => return vec![start.at],
        };
        dates.sort();
        for d in dates {
            let at = d.and_time(time);
            if at < start.at {
                continue;
            }
            let Some(ts) = start.timestamp(at) else { continue };
            if ts > to || until.is_some_and(|u| ts > u) || out.len() >= count {
                return out;
            }
            out.push(at);
        }
    }
    out
}

/// Events overlapping `from..to`, earliest first.
pub fn parse_ics(text: &str, from: i64, to: i64) -> Vec<Event> {
    let raw = raw_events(text);
    let replaced: Vec<(&str, i64)> = raw.iter().filter_map(|e| Some((e.uid.as_str(), e.replaces?))).collect();
    let mut out = Vec::new();
    for e in &raw {
        let Some(start) = e.start else { continue };
        if e.cancelled {
            continue;
        }
        let length = match (e.end, e.duration) {
            (Some(end), _) => end.timestamp(end.at).zip(start.timestamp(start.at)).map_or(0, |(b, a)| b - a),
            (None, Some(d)) => d,
            (None, None) if start.all_day => 86400,
            (None, None) => 0,
        }
        .max(0);
        for at in occurrences(start, if e.replaces.is_some() { "" } else { &e.rule }, to) {
            let Some(begins) = start.timestamp(at) else { continue };
            let moved = e.replaces.is_none() && replaced.iter().any(|(uid, t)| *uid == e.uid && *t == begins);
            if moved || e.skipped.contains(&begins) || begins + length < from || begins > to {
                continue;
            }
            out.push(Event {
                title: if e.title.is_empty() { "Untitled".to_string() } else { e.title.clone() },
                start: begins,
                end: begins + length,
                all_day: start.all_day,
                join: e.join.clone(),
            });
        }
    }
    out.sort_by_key(|e| (e.start, e.end));
    out.truncate(1000);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> i64 {
        let s = Stamp::parse(s).unwrap();
        s.timestamp(s.at).unwrap()
    }

    #[test]
    fn repeats_skips_and_moves() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Stand\r\n up\r\nDTSTART;TZID=Asia/Kolkata:20261207T100000\r\n\
DTEND;TZID=Asia/Kolkata:20261207T101500\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=6\r\nEXDATE;TZID=Asia/Kolkata:20261209T100000\r\n\
DESCRIPTION:Join https://meet.google.com/abc-defg-hij today\r\nBEGIN:VALARM\r\nDESCRIPTION:Reminder\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Stand up (late)\r\nRECURRENCE-ID;TZID=Asia/Kolkata:20261214T100000\r\nDTSTART:20261214T150000\r\n\
DURATION:PT15M\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20261225\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse_ics(ics, ts("20261201"), ts("20270101"));
        let starts: Vec<i64> = events.iter().map(|e| e.start).collect();
        let expected = ["20261207T100000", "20261214T150000", "20261216T100000", "20261221T100000", "20261223T100000", "20261225"];
        assert_eq!(starts, expected.map(ts));
        assert_eq!(events[0].title, "Standup");
        assert_eq!(events[0].end - events[0].start, 900);
        assert_eq!(events[0].join.as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert_eq!(events[1].title, "Stand up (late)");
        assert!(events[5].all_day);
    }

    #[test]
    fn monthly_by_weekday_and_look_alike_links() {
        let ics = "BEGIN:VEVENT\nSUMMARY:Review\nDTSTART:20261030T090000\nRRULE:FREQ=MONTHLY;BYDAY=-1FR;UNTIL=20261231\nEND:VEVENT\n";
        let starts: Vec<i64> = parse_ics(ics, ts("20261001"), ts("20270301")).iter().map(|e| e.start).collect();
        assert_eq!(starts, ["20261030T090000", "20261127T090000", "20261225T090000"].map(ts));
        assert_eq!(meeting_link("https://zoom.us.evil.example/j/1"), None);
        assert_eq!(meeting_link("see https://acme.zoom.us/j/1?x=2"), Some("https://acme.zoom.us/j/1?x=2".to_string()));
    }

    #[test]
    fn reads_a_forecast() {
        let body = r#"{"current":{"time":"2026-12-25T14:15","temperature_2m":23.6,"weather_code":3},
          "hourly":{"time":["2026-12-25T14:00","2026-12-25T15:00","2026-12-25T16:00"],"temperature_2m":[23,24.4,22],"weather_code":[3,61,0]},
          "daily":{"time":["2026-12-25","2026-12-26"],"weather_code":[3,0],"temperature_2m_max":[25.2,26],"temperature_2m_min":[14.8,15]}}"#;
        let w = parse_weather("Pune", body).unwrap();
        assert_eq!((w.temp, w.high, w.low), (24, 25, 15));
        assert_eq!((w.hours[0].label.as_str(), w.hours[0].temp, w.hours.len()), ("3 PM", 24, 2));
        assert_eq!((w.days[0].label.as_str(), w.days[0].low), ("Sat", Some(15)));
    }

    /// One real request for a well-known city.
    #[test]
    #[ignore = "needs the network"]
    fn probe_weather() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let weather = fetch_weather("London");
        println!("{weather:?}");
        assert!(weather.is_some());
    }
}
