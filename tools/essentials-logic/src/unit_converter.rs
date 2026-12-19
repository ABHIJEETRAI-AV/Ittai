//! Unit Converter logic: data-driven unit tables, offset-aware temperatures,
//! decimal and binary data storage units, and a parser for strings like
//! `5 km in miles` for launcher instant answers. No currency (needs network).

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// Conversion categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    /// Length.
    Length,
    /// Weight (mass).
    Weight,
    /// Temperature (offset-aware).
    Temperature,
    /// Area.
    Area,
    /// Volume.
    Volume,
    /// Speed.
    Speed,
    /// Data storage (decimal and binary units).
    DataStorage,
    /// Time.
    Time,
    /// Pressure.
    Pressure,
}

impl Category {
    /// All categories in display order.
    pub fn all() -> &'static [Category] {
        &[
            Category::Length,
            Category::Weight,
            Category::Temperature,
            Category::Area,
            Category::Volume,
            Category::Speed,
            Category::DataStorage,
            Category::Time,
            Category::Pressure,
        ]
    }

    /// Stable id.
    pub fn id(self) -> &'static str {
        match self {
            Self::Length => "length",
            Self::Weight => "weight",
            Self::Temperature => "temperature",
            Self::Area => "area",
            Self::Volume => "volume",
            Self::Speed => "speed",
            Self::DataStorage => "data-storage",
            Self::Time => "time",
            Self::Pressure => "pressure",
        }
    }

    /// Display label. UI layers translate this string.
    pub fn label(self) -> &'static str {
        match self {
            Self::Length => "Length",
            Self::Weight => "Weight",
            Self::Temperature => "Temperature",
            Self::Area => "Area",
            Self::Volume => "Volume",
            Self::Speed => "Speed",
            Self::DataStorage => "Data storage",
            Self::Time => "Time",
            Self::Pressure => "Pressure",
        }
    }
}

/// One unit definition. Values convert to the category base unit with
/// `base = value * factor + offset`, and back with
/// `value = (base - offset) / factor`. Non-temperature units use offset 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitDef {
    /// Stable id.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Short symbol.
    pub symbol: &'static str,
    /// Category.
    pub category: Category,
    /// Multiplicative factor to the base unit.
    pub factor: f64,
    /// Additive offset to the base unit (temperature only).
    pub offset: f64,
    /// Lowercase aliases accepted by the parser.
    pub aliases: &'static [&'static str],
}

impl UnitDef {
    /// Label for dropdowns: name plus symbol.
    pub fn display_label(&self) -> String {
        if self.name.contains(self.symbol) {
            self.name.to_string()
        } else {
            format!("{} ({})", self.name, self.symbol)
        }
    }
}

const fn unit(
    id: &'static str,
    name: &'static str,
    symbol: &'static str,
    category: Category,
    factor: f64,
    aliases: &'static [&'static str],
) -> UnitDef {
    UnitDef {
        id,
        name,
        symbol,
        category,
        factor,
        offset: 0.0,
        aliases,
    }
}

const fn temp(
    id: &'static str,
    name: &'static str,
    symbol: &'static str,
    factor: f64,
    offset: f64,
    aliases: &'static [&'static str],
) -> UnitDef {
    UnitDef {
        id,
        name,
        symbol,
        category: Category::Temperature,
        factor,
        offset,
        aliases,
    }
}

/// All supported units. Data-driven; add a row here to add a unit.
pub const UNITS: &[UnitDef] = &[
    // Length (base: meter)
    unit(
        "m",
        "Meter",
        "m",
        Category::Length,
        1.0,
        &["m", "meter", "meters", "metre", "metres"],
    ),
    unit(
        "km",
        "Kilometer",
        "km",
        Category::Length,
        1_000.0,
        &["km", "kilometer", "kilometers", "kilometre", "kilometres"],
    ),
    unit(
        "cm",
        "Centimeter",
        "cm",
        Category::Length,
        0.01,
        &[
            "cm",
            "centimeter",
            "centimeters",
            "centimetre",
            "centimetres",
        ],
    ),
    unit(
        "mm",
        "Millimeter",
        "mm",
        Category::Length,
        0.001,
        &[
            "mm",
            "millimeter",
            "millimeters",
            "millimetre",
            "millimetres",
        ],
    ),
    unit(
        "mi",
        "Mile",
        "mi",
        Category::Length,
        1_609.344,
        &["mi", "mile", "miles"],
    ),
    unit(
        "yd",
        "Yard",
        "yd",
        Category::Length,
        0.9144,
        &["yd", "yard", "yards"],
    ),
    unit(
        "ft",
        "Foot",
        "ft",
        Category::Length,
        0.3048,
        &["ft", "foot", "feet"],
    ),
    unit(
        "in",
        "Inch",
        "in",
        Category::Length,
        0.0254,
        &["in", "inch", "inches"],
    ),
    // Weight (base: kilogram)
    unit(
        "kg",
        "Kilogram",
        "kg",
        Category::Weight,
        1.0,
        &["kg", "kilogram", "kilograms"],
    ),
    unit(
        "g",
        "Gram",
        "g",
        Category::Weight,
        0.001,
        &["g", "gram", "grams"],
    ),
    unit(
        "mg",
        "Milligram",
        "mg",
        Category::Weight,
        1e-6,
        &["mg", "milligram", "milligrams"],
    ),
    unit(
        "t",
        "Tonne",
        "t",
        Category::Weight,
        1_000.0,
        &["t", "tonne", "tonnes", "metric ton", "metric tons"],
    ),
    unit(
        "lb",
        "Pound",
        "lb",
        Category::Weight,
        0.453_592_37,
        &["lb", "lbs", "pound", "pounds"],
    ),
    unit(
        "oz",
        "Ounce",
        "oz",
        Category::Weight,
        0.028_349_523_125,
        &["oz", "ounce", "ounces"],
    ),
    unit(
        "st",
        "Stone",
        "st",
        Category::Weight,
        6.350_293_18,
        &["st", "stone", "stones"],
    ),
    // Temperature (base: kelvin): base = value * factor + offset
    temp(
        "c",
        "Celsius",
        "C",
        1.0,
        273.15,
        &["c", "°c", "celsius", "centigrade", "degc"],
    ),
    temp(
        "f",
        "Fahrenheit",
        "F",
        5.0 / 9.0,
        255.372_222_222_222_2,
        &["f", "°f", "fahrenheit", "degf"],
    ),
    temp("k", "Kelvin", "K", 1.0, 0.0, &["k", "kelvin"]),
    temp("r", "Rankine", "R", 5.0 / 9.0, 0.0, &["r", "°r", "rankine"]),
    // Area (base: square meter)
    unit(
        "m2",
        "Square meter",
        "m²",
        Category::Area,
        1.0,
        &[
            "m2",
            "m²",
            "sqm",
            "square meter",
            "square meters",
            "square metre",
            "square metres",
        ],
    ),
    unit(
        "km2",
        "Square kilometer",
        "km²",
        Category::Area,
        1_000_000.0,
        &[
            "km2",
            "km²",
            "sqkm",
            "square kilometer",
            "square kilometers",
        ],
    ),
    unit(
        "cm2",
        "Square centimeter",
        "cm²",
        Category::Area,
        0.0001,
        &["cm2", "cm²", "sqcm"],
    ),
    unit(
        "ha",
        "Hectare",
        "ha",
        Category::Area,
        10_000.0,
        &["ha", "hectare", "hectares"],
    ),
    unit(
        "acre",
        "Acre",
        "ac",
        Category::Area,
        4_046.856_422_4,
        &["acre", "acres"],
    ),
    unit(
        "ft2",
        "Square foot",
        "ft²",
        Category::Area,
        0.092_903_04,
        &["ft2", "ft²", "sqft", "square foot", "square feet"],
    ),
    unit(
        "in2",
        "Square inch",
        "in²",
        Category::Area,
        0.000_645_16,
        &["in2", "in²", "sqin", "square inch", "square inches"],
    ),
    unit(
        "mi2",
        "Square mile",
        "mi²",
        Category::Area,
        2_589_988.110_336,
        &["mi2", "mi²", "sqmi", "square mile", "square miles"],
    ),
    // Volume (base: liter)
    unit(
        "l",
        "Liter",
        "L",
        Category::Volume,
        1.0,
        &["l", "liter", "liters", "litre", "litres"],
    ),
    unit(
        "ml",
        "Milliliter",
        "mL",
        Category::Volume,
        0.001,
        &[
            "ml",
            "milliliter",
            "milliliters",
            "millilitre",
            "millilitres",
        ],
    ),
    unit(
        "m3",
        "Cubic meter",
        "m³",
        Category::Volume,
        1_000.0,
        &[
            "m3",
            "m³",
            "cubic meter",
            "cubic meters",
            "cubic metre",
            "cubic metres",
        ],
    ),
    unit(
        "cm3",
        "Cubic centimeter",
        "cm³",
        Category::Volume,
        0.001,
        &["cm3", "cm³", "cc", "cubic centimeter", "cubic centimeters"],
    ),
    unit(
        "tsp",
        "US teaspoon",
        "tsp",
        Category::Volume,
        0.004_928_921_593_75,
        &["tsp", "teaspoon", "teaspoons"],
    ),
    unit(
        "tbsp",
        "US tablespoon",
        "tbsp",
        Category::Volume,
        0.014_786_764_781_25,
        &["tbsp", "tablespoon", "tablespoons"],
    ),
    unit(
        "floz",
        "US fluid ounce",
        "fl oz",
        Category::Volume,
        0.029_573_529_562_5,
        &["floz", "fl oz", "fluid ounce", "fluid ounces"],
    ),
    unit(
        "cup",
        "US cup",
        "cup",
        Category::Volume,
        0.236_588_236_5,
        &["cup", "cups", "us cup", "us cups"],
    ),
    unit(
        "pt",
        "US pint",
        "pt",
        Category::Volume,
        0.473_176_473,
        &["pt", "pint", "pints", "us pint", "us pints"],
    ),
    unit(
        "gal",
        "US gallon",
        "gal",
        Category::Volume,
        3.785_411_784,
        &["gal", "gallon", "gallons", "us gallon", "us gallons"],
    ),
    unit(
        "impgal",
        "Imperial gallon",
        "imp gal",
        Category::Volume,
        4.546_09,
        &["imperial gallon", "imperial gallons", "impgal"],
    ),
    // Speed (base: meter per second)
    unit(
        "mps",
        "Meter per second",
        "m/s",
        Category::Speed,
        1.0,
        &["m/s", "mps", "meter per second", "meters per second"],
    ),
    unit(
        "kmh",
        "Kilometer per hour",
        "km/h",
        Category::Speed,
        1.0 / 3.6,
        &[
            "km/h",
            "kmh",
            "kph",
            "kilometer per hour",
            "kilometers per hour",
        ],
    ),
    unit(
        "mph",
        "Mile per hour",
        "mph",
        Category::Speed,
        0.447_04,
        &["mph", "mi/h", "mile per hour", "miles per hour"],
    ),
    unit(
        "knot",
        "Knot",
        "kn",
        Category::Speed,
        0.514_444_444_444_444_4,
        &["kn", "kt", "knot", "knots"],
    ),
    unit(
        "fps",
        "Foot per second",
        "ft/s",
        Category::Speed,
        0.3048,
        &["ft/s", "fps", "foot per second", "feet per second"],
    ),
    // Data storage (base: byte). Decimal and binary units are labeled clearly.
    unit(
        "bit",
        "Bit",
        "bit",
        Category::DataStorage,
        0.125,
        &["bit", "bits", "b"],
    ),
    unit(
        "byte",
        "Byte",
        "B",
        Category::DataStorage,
        1.0,
        &["byte", "bytes"],
    ),
    unit(
        "kb",
        "Kilobyte (decimal, 1000 bytes)",
        "KB",
        Category::DataStorage,
        1_000.0,
        &["kb", "kilobyte", "kilobytes"],
    ),
    unit(
        "mb",
        "Megabyte (decimal, 1000 KB)",
        "MB",
        Category::DataStorage,
        1_000_000.0,
        &["mb", "megabyte", "megabytes"],
    ),
    unit(
        "gb",
        "Gigabyte (decimal, 1000 MB)",
        "GB",
        Category::DataStorage,
        1_000_000_000.0,
        &["gb", "gigabyte", "gigabytes"],
    ),
    unit(
        "tb",
        "Terabyte (decimal, 1000 GB)",
        "TB",
        Category::DataStorage,
        1_000_000_000_000.0,
        &["tb", "terabyte", "terabytes"],
    ),
    unit(
        "kib",
        "Kibibyte (binary, 1024 bytes)",
        "KiB",
        Category::DataStorage,
        1_024.0,
        &["kib", "kibibyte", "kibibytes"],
    ),
    unit(
        "mib",
        "Mebibyte (binary, 1024 KiB)",
        "MiB",
        Category::DataStorage,
        1_048_576.0,
        &["mib", "mebibyte", "mebibytes"],
    ),
    unit(
        "gib",
        "Gibibyte (binary, 1024 MiB)",
        "GiB",
        Category::DataStorage,
        1_073_741_824.0,
        &["gib", "gibibyte", "gibibytes"],
    ),
    unit(
        "tib",
        "Tebibyte (binary, 1024 GiB)",
        "TiB",
        Category::DataStorage,
        1_099_511_627_776.0,
        &["tib", "tebibyte", "tebibytes"],
    ),
    // Time (base: second)
    unit(
        "ms",
        "Millisecond",
        "ms",
        Category::Time,
        0.001,
        &["ms", "millisecond", "milliseconds"],
    ),
    unit(
        "s",
        "Second",
        "s",
        Category::Time,
        1.0,
        &["s", "sec", "second", "seconds"],
    ),
    unit(
        "min",
        "Minute",
        "min",
        Category::Time,
        60.0,
        &["min", "minute", "minutes"],
    ),
    unit(
        "h",
        "Hour",
        "h",
        Category::Time,
        3_600.0,
        &["h", "hr", "hour", "hours"],
    ),
    unit(
        "day",
        "Day",
        "d",
        Category::Time,
        86_400.0,
        &["day", "days", "d"],
    ),
    unit(
        "week",
        "Week",
        "wk",
        Category::Time,
        604_800.0,
        &["week", "weeks", "wk"],
    ),
    // Pressure (base: pascal)
    unit(
        "pa",
        "Pascal",
        "Pa",
        Category::Pressure,
        1.0,
        &["pa", "pascal", "pascals"],
    ),
    unit(
        "kpa",
        "Kilopascal",
        "kPa",
        Category::Pressure,
        1_000.0,
        &["kpa", "kilopascal", "kilopascals"],
    ),
    unit(
        "bar",
        "Bar",
        "bar",
        Category::Pressure,
        100_000.0,
        &["bar", "bars"],
    ),
    unit(
        "atm",
        "Atmosphere",
        "atm",
        Category::Pressure,
        101_325.0,
        &["atm", "atmosphere", "atmospheres"],
    ),
    unit(
        "psi",
        "Pound per square inch",
        "psi",
        Category::Pressure,
        6_894.757_293_168,
        &["psi"],
    ),
    unit(
        "mmhg",
        "Millimeter of mercury",
        "mmHg",
        Category::Pressure,
        133.322_387_415,
        &["mmhg", "mm hg"],
    ),
];

/// Units in one category.
pub fn units_in(category: Category) -> Vec<&'static UnitDef> {
    UNITS
        .iter()
        .filter(|unit| unit.category == category)
        .collect()
}

/// Find a unit by id.
pub fn unit_by_id(id: &str) -> Option<&'static UnitDef> {
    UNITS.iter().find(|unit| unit.id == id)
}

fn normalize_token(token: &str) -> String {
    token
        .trim()
        .to_lowercase()
        .replace('º', "°")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Find a unit by symbol, name or alias. If `category` is given, only that
/// category is searched.
pub fn resolve_unit(token: &str, category: Option<Category>) -> Option<&'static UnitDef> {
    let normalized = normalize_token(token);
    if normalized.is_empty() {
        return None;
    }
    let compact: String = normalized
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    let matches = |unit: &&UnitDef| {
        normalize_token(unit.symbol) == normalized
            || normalize_token(unit.name) == normalized
            || unit.aliases.iter().any(|alias| *alias == normalized)
            || unit
                .aliases
                .iter()
                .any(|alias| alias.replace(' ', "") == compact)
            || unit.id == compact
    };
    UNITS
        .iter()
        .filter(|unit| category.is_none_or(|wanted| unit.category == wanted))
        .find(matches)
}

/// Convert a value between two units of the same category.
pub fn convert(value: f64, from: &UnitDef, to: &UnitDef) -> Result<f64, String> {
    if from.category != to.category {
        return Err(format!(
            "cannot convert {} to {}",
            from.category.label().to_lowercase(),
            to.category.label().to_lowercase()
        ));
    }
    let base = value * from.factor + from.offset;
    Ok((base - to.offset) / to.factor)
}

/// One parsed conversion result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conversion {
    /// Original query.
    pub query: String,
    /// Category id.
    pub category: String,
    /// Source unit id.
    pub from: String,
    /// Target unit id.
    pub to: String,
    /// Input value.
    pub value: f64,
    /// Converted value.
    pub result: f64,
    /// Clean display string for the result.
    pub formatted: String,
}

/// Parse a query such as `5 km in miles`, `100 C to F` or `1 gib in mb`.
pub fn parse_query(query: &str) -> Result<Conversion, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("type something like 5 km in miles".into());
    }
    let lower = trimmed.to_lowercase();
    let split = lower
        .find(" in ")
        .or_else(|| lower.find(" to "))
        .ok_or_else(|| "use the form 5 km in miles".to_string())?;
    let left = trimmed[..split].trim();
    let right = trimmed[split + 4..].trim();
    if right.is_empty() {
        return Err("missing target unit".into());
    }
    // Split the number from the source unit.
    let mut number_end = 0usize;
    let mut seen_dot = false;
    let mut seen_digit = false;
    let bytes = left.as_bytes();
    if number_end < bytes.len() && (bytes[number_end] == b'+' || bytes[number_end] == b'-') {
        number_end += 1;
    }
    while number_end < left.len() {
        let ch = left.as_bytes()[number_end] as char;
        if ch.is_ascii_digit() {
            seen_digit = true;
            number_end += 1;
        } else if ch == '.' && !seen_dot {
            seen_dot = true;
            number_end += 1;
        } else {
            break;
        }
    }
    if !seen_digit {
        return Err("the value must start with a number".into());
    }
    let value: f64 = left[..number_end]
        .parse()
        .map_err(|_| "invalid number".to_string())?;
    if !value.is_finite() {
        return Err("number is too large".into());
    }
    let from_token = left[number_end..].trim();
    if from_token.is_empty() {
        return Err("missing source unit".into());
    }
    let from =
        resolve_unit(from_token, None).ok_or_else(|| format!("unknown unit `{from_token}`"))?;
    let to = resolve_unit(right, Some(from.category))
        .or_else(|| resolve_unit(right, None))
        .ok_or_else(|| format!("unknown unit `{right}`"))?;
    if to.category != from.category {
        return Err(format!(
            "cannot convert {} to {}",
            from.category.label().to_lowercase(),
            to.category.label().to_lowercase()
        ));
    }
    let result = convert(value, from, to)?;
    Ok(Conversion {
        query: trimmed.to_string(),
        category: from.category.id().to_string(),
        from: from.id.to_string(),
        to: to.id.to_string(),
        value,
        result,
        formatted: crate::calculator::format_value(result),
    })
}

/// Tool spec for Unit Converter.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "unit-converter".into(),
        name: "Unit Converter".into(),
        short_description: "Length, weight, temperature, data and more".into(),
        long_description: "Converts length, weight, offset-aware temperature, area, volume, speed, decimal and binary data storage, time and pressure. No currency: it needs the network, so an optional plugin can fetch rates only when asked.".into(),
        category: ToolCategory::System,
        keywords: vec![
            "unit".into(),
            "convert".into(),
            "converter".into(),
            "length".into(),
            "weight".into(),
            "temperature".into(),
            "data".into(),
            "speed".into(),
        ],
        icon: "converter".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-essentials".into(),
            args: vec!["run".into(), "unit-converter".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Headless `--json` mode. Reads a query from `--query=<text>` or stdin.
pub fn run_headless(stdin: &str, flags: &[String]) -> Result<JsonValue, String> {
    let mut query = stdin.trim().to_string();
    for flag in flags {
        if let Some(value) = flag.strip_prefix("--query=") {
            query = value.to_string();
        }
    }
    let conversion = parse_query(&query)?;
    Ok(json!({
        "tool": "unit-converter",
        "query": conversion.query,
        "category": conversion.category,
        "from": conversion.from,
        "to": conversion.to,
        "value": conversion.value,
        "result": conversion.result,
        "formatted": conversion.formatted,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(actual: f64, expected: f64) {
        let tolerance = expected.abs() * 1e-9 + 1e-12;
        assert!(
            (actual - expected).abs() <= tolerance,
            "expected {expected}, got {actual}"
        );
    }

    fn convert_query(query: &str) -> f64 {
        parse_query(query).unwrap().result
    }

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "unit-converter");
        assert_eq!(spec.icon, "converter");
    }

    #[test]
    fn length_weight_area_volume_speed_time_pressure() {
        approx(convert_query("5 km in miles"), 3.106_855_961_753_121);
        approx(convert_query("1 mi to km"), 1.609_344);
        approx(convert_query("1 kg in lb"), 2.204_622_621_848_775_6);
        approx(convert_query("16 oz in lb"), 1.0);
        approx(convert_query("1 acre in m2"), 4_046.856_422_4);
        approx(convert_query("2 ha in acres"), 4.942_107_629_343_306);
        approx(convert_query("1 l in ml"), 1_000.0);
        approx(convert_query("1 us cup in ml"), 236.588_236_5);
        approx(convert_query("60 mph in km/h"), 96.56064);
        approx(convert_query("1 knot in km/h"), 1.852);
        approx(convert_query("1 day in hours"), 24.0);
        approx(convert_query("1 bar in psi"), 14.503_773_773_021_683);
    }

    #[test]
    fn temperature_is_offset_aware() {
        approx(convert_query("0 C in F"), 32.0);
        approx(convert_query("100 C to F"), 212.0);
        approx(convert_query("32 F in C"), 0.0);
        approx(convert_query("0 C in K"), 273.15);
        approx(convert_query("0 K in C"), -273.15);
        approx(convert_query("491.67 R in F"), 32.0);
        approx(convert_query("-40 C in F"), -40.0);
    }

    #[test]
    fn data_storage_labels_decimal_and_binary() {
        let decimal = unit_by_id("gb").unwrap();
        let binary = unit_by_id("gib").unwrap();
        assert!(decimal.name.contains("decimal"));
        assert!(binary.name.contains("binary"));
        approx(convert_query("1 GB in bytes"), 1_000_000_000.0);
        approx(convert_query("1 GiB in bytes"), 1_073_741_824.0);
        approx(convert_query("1 GiB in MiB"), 1_024.0);
        approx(
            convert_query("1 GB in GiB"),
            1_000_000_000.0 / 1_073_741_824.0,
        );
        approx(convert_query("8 bits in bytes"), 1.0);
    }

    #[test]
    fn parser_errors_are_clear_and_queries_parse() {
        let conversion = parse_query("  5 km in miles ").unwrap();
        assert_eq!(conversion.category, "length");
        assert_eq!(conversion.from, "km");
        assert_eq!(conversion.to, "mi");
        assert_eq!(conversion.formatted, "3.1068559612");
        assert!(parse_query("").is_err());
        assert!(parse_query("5 km").is_err());
        assert!(parse_query("abc km in m").is_err());
        assert!(
            parse_query("5 km in kg")
                .unwrap_err()
                .contains("cannot convert")
        );
        assert!(
            parse_query("5 km in zzz")
                .unwrap_err()
                .contains("unknown unit")
        );
        assert!(
            parse_query("5 zzz in m")
                .unwrap_err()
                .contains("unknown unit")
        );
    }

    #[test]
    fn every_category_has_units_and_converts_to_base() {
        for category in Category::all() {
            let units = units_in(*category);
            assert!(units.len() >= 3, "{:?} has too few units", category);
            for unit in &units {
                let base = convert(1.0, unit, units[0]).unwrap();
                let back = convert(base, units[0], unit).unwrap();
                approx(back, 1.0);
            }
        }
        assert_eq!(resolve_unit("°C", None).unwrap().id, "c");
        assert_eq!(resolve_unit("  MILES ", None).unwrap().id, "mi");
    }

    #[test]
    fn headless_json_and_stdin() {
        let value = run_headless("5 km in miles", &[]).unwrap();
        assert_eq!(value["tool"], "unit-converter");
        assert_eq!(value["from"], "km");
        assert_eq!(value["to"], "mi");
        let value = run_headless("", &["--query=1 GiB in MB".into()]).unwrap();
        assert_eq!(value["formatted"], "1073.741824");
        assert!(run_headless("bad query", &[]).is_err());
    }
}
