//! The Agent tab's values for the own agent: a price as its sheet reads it, the effort as its pull-down shows it and
//! what the tab says of the models an endpoint offers.

use ide_agent::Price;
use splat_i18n::tf;

/// The price of `model` from the texts of its sheet, dollars per million tokens with a decimal point or comma; `None`
/// without a model or with an amount that is no number of at least zero.
pub fn price(model: &str, input: &str, output: &str) -> Option<(String, Price)> {
    let number = |text: &str| text.trim().replace(',', ".").parse::<f64>();
    match (model.trim(), number(input), number(output)) {
        (id, Ok(input), Ok(output)) if !id.is_empty() && input >= 0.0 && output >= 0.0 => {
            Some((id.to_string(), Price::new(input, output)))
        }
        _ => None,
    }
}

/// Where `effort` stands in the pull-down whose first item is the provider's default and whose others are `efforts`.
pub fn effort_index(effort: Option<&str>, efforts: &[&str]) -> usize {
    effort
        .and_then(|e| efforts.iter().position(|x| *x == e))
        .map_or(0, |n| n + 1)
}

/// The effort chosen at `index` of that pull-down; `None` for the default or no choice.
pub fn effort_at(index: isize, efforts: &[&str]) -> Option<String> {
    usize::try_from(index - 1)
        .ok()
        .and_then(|n| efforts.get(n))
        .map(|e| (*e).to_string())
}

/// What the tab says once the endpoint `name` listed its `count` models.
pub fn models_offered(name: &str, count: usize) -> String {
    match count {
        1 => tf("{} bietet ein Modell.", &[name]),
        count => tf("{} bietet {} Modelle.", &[name, &count.to_string()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EFFORTS: [&str; 3] = ["low", "medium", "high"];

    #[test]
    fn a_price_takes_a_decimal_comma_or_point() {
        let (model, price) = price(" gpt-x ", "1,25", " 10.5 ").unwrap();
        assert_eq!(model, "gpt-x");
        assert_eq!((price.input, price.output), (1.25, 10.5));
        assert!(super::price("free", "0", "0").is_some());
    }

    #[test]
    fn a_price_without_a_model_or_with_a_bad_amount_is_refused() {
        assert!(price(" ", "1", "2").is_none());
        assert!(price("gpt-x", "", "2").is_none());
        assert!(price("gpt-x", "1", "zwei").is_none());
        assert!(price("gpt-x", "-1", "2").is_none());
        assert!(price("gpt-x", "1", "NaN").is_none());
        assert!(price("gpt-x", "1,000.5", "2").is_none());
    }

    #[test]
    fn the_default_effort_is_the_first_item_and_an_unknown_one_falls_back_to_it() {
        assert_eq!(effort_index(None, &EFFORTS), 0);
        assert_eq!(effort_index(Some("low"), &EFFORTS), 1);
        assert_eq!(effort_index(Some("high"), &EFFORTS), 3);
        assert_eq!(effort_index(Some("max"), &EFFORTS), 0);
    }

    #[test]
    fn the_item_chosen_names_its_effort_and_the_default_none() {
        assert_eq!(effort_at(0, &EFFORTS), None);
        assert_eq!(effort_at(-1, &EFFORTS), None);
        assert_eq!(effort_at(1, &EFFORTS).as_deref(), Some("low"));
        assert_eq!(effort_at(3, &EFFORTS).as_deref(), Some("high"));
        assert_eq!(effort_at(4, &EFFORTS), None);
        for effort in EFFORTS {
            let index = isize::try_from(effort_index(Some(effort), &EFFORTS)).unwrap();
            assert_eq!(effort_at(index, &EFFORTS).as_deref(), Some(effort));
        }
    }

    #[test]
    fn one_model_reads_in_the_singular() {
        assert_eq!(models_offered("Ollama", 1), "Ollama bietet ein Modell.");
        assert_eq!(models_offered("Ollama", 3), "Ollama bietet 3 Modelle.");
        assert_eq!(models_offered("Ollama", 0), "Ollama bietet 0 Modelle.");
    }
}
