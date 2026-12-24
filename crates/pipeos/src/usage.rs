//! How what the assistant cost (#387) is said, by the Usage page and by
//! `pipeos usage`. The figures are `pipeosd`'s; only the words are here, so
//! that the two say the same.

use door::Used;

/// What the price is, and is not.
pub const PRICE: &str = "The price is what the assistant itself gave, in US dollars. With a Claude subscription it is not a bill: it is what the same calls would have cost without one.";
/// What is not in the figures.
pub const LEFT_OUT: &str =
    "A call that was cut off gave no figures and is not counted. Nothing is stopped for what it costs.";

/// What the calls cost, as far as the assistant said.
pub fn cost(used: &Used) -> String {
    if used.calls == 0 {
        return "Nothing".into();
    }
    if used.without_price >= used.calls {
        return "Price not known".into();
    }
    let price = match used.price {
        1..10_000 => "less than $0.01".to_string(),
        price => {
            let cents = price.saturating_add(5_000) / 10_000;
            format!("${}.{:02}", grouped(cents / 100), cents % 100)
        }
    };
    match used.without_price {
        0 => price,
        left_out => format!("{price}, not counting {}", calls(left_out)),
    }
}

/// How much was used.
pub fn amount(used: &Used) -> String {
    format!(
        "{}, {} tokens read, {} written",
        calls(used.calls),
        grouped(used.tokens_in),
        grouped(used.tokens_out)
    )
}

fn calls(many: u64) -> String {
    format!("{} {}", grouped(many), if many == 1 { "call" } else { "calls" })
}

/// 1234567 as 1,234,567.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The name of a job's part, as a person knows it.
pub fn role(role: &str) -> &str {
    match role {
        "coordinator" => "Coordinator",
        "builder" => "Builder",
        "tester" => "Tester",
        "runner" => "Runner",
        "tester-and-runner" => "Tester and runner",
        "resident" => "This box's own assistant",
        "writer" => "Writing a job's script",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_that_is_not_known_is_never_added_up_as_nothing() {
        let used = |calls, price, without_price| Used {
            calls,
            price,
            without_price,
            ..Used::default()
        };
        assert_eq!(cost(&used(2, 0, 2)), "Price not known");
        assert_eq!(cost(&used(3, 1_234_567_890, 1)), "$1,234.57, not counting 1 call");
        assert_eq!(cost(&used(1, 60, 0)), "less than $0.01");
    }
}
