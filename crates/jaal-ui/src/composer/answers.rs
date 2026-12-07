use jiff::{Timestamp, tz::TimeZone};

pub(super) fn answer(query: &str, folded: &str, now: i64) -> Option<String> {
    if let Some(value) = calendar(folded, now) {
        return Some(value);
    }
    if let Some(value) = conversion(folded) {
        return Some(value);
    }
    // Chromium can supply a richer calculator answer later. Evaluate the
    // common arithmetic operators immediately, including when offline.
    if query.len() > 128 || !query.contains(['+', '-', '*', '/', '^', '×', '÷']) {
        return None;
    }
    let expression = query
        .trim_end_matches('=')
        .replace('×', "*")
        .replace('÷', "/");
    let mut input = expression.as_str();
    let value = arithmetic(&mut input, 0, 0)?;
    (input.trim().is_empty() && value.is_finite()).then(|| number(value))
}

fn number(value: f64) -> String {
    if value != 0. && !(1e-8..1e12).contains(&value.abs()) {
        return format!("{value:e}");
    }
    let shown = format!("{value:.8}");
    shown.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn take(input: &mut &str, op: char) -> bool {
    *input = input.trim_start();
    if let Some(rest) = input.strip_prefix(op) {
        *input = rest;
        return true;
    }
    false
}

fn arithmetic(input: &mut &str, precedence: u8, depth: u8) -> Option<f64> {
    if depth == 48 {
        return None;
    }
    let mut value = if take(input, '(') {
        let inside = arithmetic(input, 0, depth + 1)?;
        take(input, ')').then_some(inside)?
    } else if take(input, '-') {
        -arithmetic(input, 3, depth + 1)?
    } else if take(input, '+') {
        arithmetic(input, 3, depth + 1)?
    } else {
        let len = input
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b'.')
            .count();
        let (value, rest) = input.split_at(len);
        *input = rest;
        value.parse().ok()?
    };
    loop {
        *input = input.trim_start();
        let Some(op) = input.chars().next() else {
            break;
        };
        let (left, right) = match op {
            '+' | '-' => (1, 2),
            '*' | '/' => (2, 3),
            '^' => (3, 3),
            _ => break,
        };
        if left < precedence {
            break;
        }
        *input = &input[1..];
        let next = arithmetic(input, right, depth + 1)?;
        value = match op {
            '+' => value + next,
            '-' => value - next,
            '*' => value * next,
            '/' => value / next,
            _ => value.powf(next),
        };
    }
    Some(value)
}

fn conversion(text: &str) -> Option<String> {
    let (amount, units) = text.split_once(char::is_whitespace)?;
    let amount: f64 = amount.parse().ok()?;
    let (from, to) = units
        .trim()
        .split_once(" in ")
        .or_else(|| units.trim().split_once(" to "))?;
    let (from, to) = (from.trim(), to.trim());
    let value = match (from, to) {
        ("c" | "°c" | "celsius", "f" | "°f" | "fahrenheit") => amount * 1.8 + 32.,
        ("f" | "°f" | "fahrenheit", "c" | "°c" | "celsius") => (amount - 32.) / 1.8,
        _ => {
            let (a, scale) = unit(from)?;
            let (b, divisor) = unit(to)?;
            (a == b).then_some(amount * scale / divisor)?
        }
    };
    value.is_finite().then(|| format!("{} {to}", number(value)))
}

fn unit(name: &str) -> Option<(&'static str, f64)> {
    Some(match name {
        "km" | "kilometers" => ("length", 1000.),
        "m" | "meters" => ("length", 1.),
        "cm" | "centimeters" => ("length", 0.01),
        "mm" | "millimeters" => ("length", 0.001),
        "mi" | "mile" | "miles" => ("length", 1609.344),
        "yd" | "yards" => ("length", 0.9144),
        "ft" | "feet" => ("length", 0.3048),
        "in" | "inches" => ("length", 0.0254),
        "kg" | "kilograms" => ("mass", 1.),
        "g" | "grams" => ("mass", 0.001),
        "lb" | "lbs" | "pounds" => ("mass", 0.45359237),
        "oz" | "ounces" => ("mass", 0.028349523125),
        "l" | "liters" => ("volume", 1.),
        "ml" | "milliliters" => ("volume", 0.001),
        "us gal" | "gallons" => ("volume", 3.785411784),
        "s" | "seconds" => ("time", 1.),
        "min" | "minutes" => ("time", 60.),
        "h" | "hours" => ("time", 3600.),
        "d" | "days" => ("time", 86400.),
        _ => return None,
    })
}

fn calendar(query: &str, now: i64) -> Option<String> {
    let text = query.trim_end_matches('?');
    if let Some(zone) = text
        .strip_prefix("time in ")
        .or_else(|| text.strip_prefix("what time is it in "))
    {
        let name = match zone {
            "new york" | "nyc" => "America/New_York",
            "los angeles" | "san francisco" => "America/Los_Angeles",
            "chicago" => "America/Chicago",
            "london" => "Europe/London",
            "paris" => "Europe/Paris",
            "berlin" => "Europe/Berlin",
            "tokyo" => "Asia/Tokyo",
            "delhi" | "mumbai" | "india" => "Asia/Kolkata",
            "sydney" => "Australia/Sydney",
            _ => zone,
        };
        let time = Timestamp::from_second(now)
            .ok()?
            .to_zoned(TimeZone::get(name).ok()?);
        return Some(time.strftime("%H:%M %Z").to_string());
    }
    let days = match text {
        "today"
        | "today's date"
        | "date today"
        | "what's the date today"
        | "what is today's date" => 0,
        "tomorrow" | "tomorrow's date" | "date tomorrow" => 1,
        "yesterday" | "yesterday's date" | "date yesterday" => -1,
        "time" | "time now" | "local time" | "what time is it" => {
            let time = Timestamp::from_second(now)
                .ok()?
                .to_zoned(TimeZone::system());
            return Some(time.strftime("%H:%M %Z").to_string());
        }
        _ => {
            let date: jiff::civil::Date = text.strip_prefix("day of ")?.parse().ok()?;
            return Some(date.strftime("%A, %B %e, %Y").to_string());
        }
    };
    let date = Timestamp::from_second(now)
        .ok()?
        .to_zoned(TimeZone::system())
        .date();
    let date = date.checked_add(jiff::Span::new().days(days)).ok()?;
    Some(date.strftime("%A, %B %e, %Y").to_string())
}
