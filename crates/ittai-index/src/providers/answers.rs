//! Instant answers and system actions: math, units, time zones, lock, sleep.

use ittai_core::provider::{LauncherAction, LauncherResult, ResultGroup, ResultProvider};

/// Provider for instant answers (math, units, time zones) and system actions.
#[derive(Debug, Clone, Default)]
pub struct AnswersProvider;

impl AnswersProvider {
    /// New provider.
    pub fn new() -> Self {
        Self
    }
}

impl ResultProvider for AnswersProvider {
    fn query(&self, text: &str, limit: usize) -> Vec<LauncherResult> {
        if limit == 0 {
            return Vec::new();
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(answer) = system_action(&lower) {
            results.push(answer);
        }
        if let Some(entry) = time_answer(trimmed) {
            results.push(entry);
        }
        if let Some(entry) = unit_answer(trimmed) {
            results.push(entry);
        }
        if let Some(value) = evaluate_math(trimmed) {
            results.push(LauncherResult {
                group: ResultGroup::Answers,
                id: format!("math:{trimmed}"),
                title: format!("= {value}"),
                subtitle: "Math answer · Enter copies the result".into(),
                icon: "calculator".into(),
                origin_badge: "Answer".into(),
                primary_action: LauncherAction {
                    id: "copy-answer".into(),
                    label: "Copy".into(),
                    arguments: vec![value],
                },
                quick_actions: Vec::new(),
                score: 900,
            });
        }
        results.truncate(limit);
        results
    }
}

fn system_action(query: &str) -> Option<LauncherResult> {
    let (id, title, subtitle, command) = match query {
        "lock" | "lock screen" | "lock now" => (
            "system-lock",
            "Lock screen",
            "System action · loginctl lock-session",
            "lock",
        ),
        "sleep" | "suspend" | "sleep now" | "suspend now" => (
            "system-sleep",
            "Sleep",
            "System action · systemctl suspend",
            "suspend",
        ),
        _ => return None,
    };
    Some(LauncherResult {
        group: ResultGroup::Answers,
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        icon: "clock".into(),
        origin_badge: "Action".into(),
        primary_action: LauncherAction {
            id: "system".into(),
            label: "Run".into(),
            arguments: vec![command.into()],
        },
        quick_actions: Vec::new(),
        score: 950,
    })
}

fn time_answer(query: &str) -> Option<LauncherResult> {
    let lower = query.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("time in ")
        .or_else(|| lower.strip_prefix("what time is it in "))?;
    let city = rest.trim();
    if city.is_empty() || city.len() > 64 {
        return None;
    }
    let zone = city_to_zone(city)?;
    let tz = jiff::tz::TimeZone::get(zone).ok()?;
    let now = jiff::ZonedDateTime::now().with_time_zone(tz);
    let time = now.strftime("%H:%M").to_string();
    let date = now.strftime("%Y-%m-%d").to_string();
    let display_city = city
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    Some(LauncherResult {
        group: ResultGroup::Answers,
        id: format!("time:{zone}"),
        title: format!("{time} in {display_city}"),
        subtitle: format!("{date} · {zone}"),
        icon: "clock".into(),
        origin_badge: "Time".into(),
        primary_action: LauncherAction {
            id: "copy-answer".into(),
            label: "Copy".into(),
            arguments: vec![format!("{time} {display_city}")],
        },
        quick_actions: Vec::new(),
        score: 880,
    })
}

fn city_to_zone(city: &str) -> Option<&'static str> {
    Some(match city {
        "tokyo" => "Asia/Tokyo",
        "london" => "Europe/London",
        "new york" | "nyc" => "America/New_York",
        "los angeles" | "la" => "America/Los_Angeles",
        "san francisco" => "America/Los_Angeles",
        "chicago" => "America/Chicago",
        "toronto" => "America/Toronto",
        "paris" => "Europe/Paris",
        "berlin" | "germany" => "Europe/Berlin",
        "madrid" => "Europe/Madrid",
        "rome" => "Europe/Rome",
        "moscow" => "Europe/Moscow",
        "dubai" => "Asia/Dubai",
        "delhi" | "new delhi" | "mumbai" | "kolkata" | "bengaluru" | "bangalore" | "india" => {
            "Asia/Kolkata"
        }
        "singapore" => "Asia/Singapore",
        "shanghai" | "beijing" | "china" => "Asia/Shanghai",
        "seoul" => "Asia/Seoul",
        "sydney" => "Australia/Sydney",
        "melbourne" => "Australia/Melbourne",
        "auckland" => "Pacific/Auckland",
        "cairo" => "Africa/Cairo",
        "lagos" => "Africa/Lagos",
        "nairobi" => "Africa/Nairobi",
        "johannesburg" => "Africa/Johannesburg",
        "sao paulo" | "são paulo" => "America/Sao_Paulo",
        "mexico city" => "America/Mexico_City",
        "utc" | "gmt" => "UTC",
        _ => return None,
    })
}

fn unit_answer(query: &str) -> Option<LauncherResult> {
    let parts: Vec<&str> = query.split_whitespace().collect();
    if parts.len() < 4 {
        return None;
    }
    let value: f64 = parts[0].parse().ok()?;
    let from = parts[1].to_ascii_lowercase();
    let separator = parts[2].to_ascii_lowercase();
    if separator != "to" && separator != "in" && separator != "as" {
        return None;
    }
    let to = parts[3].to_ascii_lowercase();
    let (base_from, factor_from, family) = unit(&from)?;
    let (base_to, factor_to, family_to) = unit(&to)?;
    if family != family_to {
        return None;
    }
    let result = if family == "temp" {
        convert_temp(value, &from, &to)?
    } else {
        let _ = (base_from, base_to);
        value * factor_from / factor_to
    };
    let formatted = format_number(result);
    Some(LauncherResult {
        group: ResultGroup::Answers,
        id: format!("unit:{query}"),
        title: format!("{formatted} {to}"),
        subtitle: format!("{} {} = {formatted} {to}", format_number(value), from),
        icon: "converter".into(),
        origin_badge: "Unit".into(),
        primary_action: LauncherAction {
            id: "copy-answer".into(),
            label: "Copy".into(),
            arguments: vec![formatted],
        },
        quick_actions: Vec::new(),
        score: 860,
    })
}

fn unit(name: &str) -> Option<(&'static str, f64, &'static str)> {
    Some(match name {
        "mm" => ("m", 0.001, "length"),
        "cm" => ("m", 0.01, "length"),
        "m" => ("m", 1.0, "length"),
        "km" => ("m", 1000.0, "length"),
        "in" | "inch" | "inches" => ("m", 0.0254, "length"),
        "ft" | "foot" | "feet" => ("m", 0.3048, "length"),
        "yd" | "yard" | "yards" => ("m", 0.9144, "length"),
        "mi" | "mile" | "miles" => ("m", 1609.344, "length"),
        "mg" => ("g", 0.001, "mass"),
        "g" => ("g", 1.0, "mass"),
        "kg" => ("g", 1000.0, "mass"),
        "oz" => ("g", 28.349_523_125, "mass"),
        "lb" | "lbs" | "pound" | "pounds" => ("g", 453.592_37, "mass"),
        "ms" => ("s", 0.001, "time"),
        "s" | "sec" | "second" | "seconds" => ("s", 1.0, "time"),
        "min" | "minute" | "minutes" => ("s", 60.0, "time"),
        "h" | "hr" | "hour" | "hours" => ("s", 3600.0, "time"),
        "day" | "days" => ("s", 86_400.0, "time"),
        "b" | "byte" | "bytes" => ("b", 1.0, "data"),
        "kb" => ("b", 1000.0, "data"),
        "mb" => ("b", 1_000_000.0, "data"),
        "gb" => ("b", 1_000_000_000.0, "data"),
        "kib" => ("b", 1024.0, "data"),
        "mib" => ("b", 1_048_576.0, "data"),
        "gib" => ("b", 1_073_741_824.0, "data"),
        "kmh" | "kph" => ("m/s", 0.277_777_78, "speed"),
        "mph" => ("m/s", 0.447_04, "speed"),
        "ms-1" | "m/s" => ("m/s", 1.0, "speed"),
        "c" | "celsius" => ("c", 1.0, "temp"),
        "f" | "fahrenheit" => ("f", 1.0, "temp"),
        "k" | "kelvin" => ("k", 1.0, "temp"),
        _ => return None,
    })
}

fn convert_temp(value: f64, from: &str, to: &str) -> Option<f64> {
    let celsius = match from {
        "c" | "celsius" => value,
        "f" | "fahrenheit" => (value - 32.0) * 5.0 / 9.0,
        "k" | "kelvin" => value - 273.15,
        _ => return None,
    };
    Some(match to {
        "c" | "celsius" => celsius,
        "f" | "fahrenheit" => celsius * 9.0 / 5.0 + 32.0,
        "k" | "kelvin" => celsius + 273.15,
        _ => return None,
    })
}

fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "undefined".into();
    }
    let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{}", rounded.round() as i64)
    } else {
        let mut text = format!("{rounded:.6}");
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        text
    }
}

/// Evaluate a small arithmetic expression. Returns None when the text is not
/// a valid expression.
pub fn evaluate_math(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed.len() > 120
        || !trimmed.chars().any(|ch| ch.is_ascii_digit())
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_digit() || "+-*/%^()., _".contains(ch))
    {
        return None;
    }
    let mut parser = Parser {
        chars: trimmed
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != ',')
            .collect(),
        pos: 0,
    };
    let value = parser.expression()?;
    if parser.pos != parser.chars.len() || !value.is_finite() {
        return None;
    }
    Some(format_number(value))
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn expression(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        while let Some(ch) = self.peek() {
            if ch == '+' {
                self.pos += 1;
                value += self.term()?;
            } else if ch == '-' {
                self.pos += 1;
                value -= self.term()?;
            } else {
                break;
            }
        }
        Some(value)
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        while let Some(ch) = self.peek() {
            if ch == '*' {
                self.pos += 1;
                value *= self.power()?;
            } else if ch == '/' {
                self.pos += 1;
                let divisor = self.power()?;
                if divisor == 0.0 {
                    return None;
                }
                value /= divisor;
            } else if ch == '%' {
                self.pos += 1;
                let divisor = self.power()?;
                if divisor == 0.0 {
                    return None;
                }
                value %= divisor;
            } else {
                break;
            }
        }
        Some(value)
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.peek() == Some('^') {
            self.pos += 1;
            let exponent = self.power()?;
            Some(base.powf(exponent))
        } else {
            Some(base)
        }
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some('-') => {
                self.pos += 1;
                Some(-self.unary()?)
            }
            Some('+') => {
                self.pos += 1;
                self.unary()
            }
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<f64> {
        if self.peek() == Some('(') {
            self.pos += 1;
            let value = self.expression()?;
            if self.peek() != Some(')') {
                return None;
            }
            self.pos += 1;
            return Some(value);
        }
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() || ch == '.' {
                self.pos += 1;
            } else {
                break;
            }
        }
        if start == self.pos {
            return None;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        text.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_units_time_and_system_answers() {
        let provider = AnswersProvider::new();
        let math = provider.query("2+2*3", 5);
        assert_eq!(math[0].title, "= 8");
        let unit = provider.query("5 km to mi", 5);
        assert!(
            unit[0].title.starts_with("3.106856 mi"),
            "{}",
            unit[0].title
        );
        let temp = provider.query("100 c to f", 5);
        assert_eq!(temp[0].title, "212 f");
        let time = provider.query("time in Tokyo", 5);
        assert!(time[0].title.contains("Tokyo"));
        let lock = provider.query("lock", 5);
        assert_eq!(lock[0].title, "Lock screen");
        assert!(provider.query("not a query at all", 5).is_empty());
    }
}
