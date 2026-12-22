// Local arithmetic only. Never pass the input to a shell or scripting engine.
#[derive(Debug, PartialEq)]
pub enum Calculation {
    Answer(String),
    Incomplete,
    Error(&'static str),
}

pub fn evaluate(query: &str) -> Option<Calculation> {
    let query = query.trim();
    let explicit = query.starts_with('=');
    let input = query
        .trim_start_matches('=')
        .trim_end_matches('=')
        .trim()
        .replace('×', "*")
        .replace('÷', "/")
        .replace('−', "-");
    if input.len() > 512
        || (!explicit
            && (!input.starts_with("sqrt(")
                && !input.starts_with("pi")
                && !input.starts_with(|c: char| c.is_ascii_digit() || ".(-+".contains(c))
                || !input.contains(['+', '-', '*', '/', '^', '%', '('])))
    {
        return None;
    }
    let check = input.replace("sqrt", "").replace("pi", "");
    if !check
        .chars()
        .all(|c| c.is_ascii_digit() || c.is_ascii_whitespace() || ".()+-*/^%".contains(c))
    {
        return None;
    }
    let mut parser = Parser(&input);
    let result = parser.expression(0, 0);
    Some(match result {
        Ok(n) if parser.0.trim().is_empty() && n.is_finite() => {
            let value = if n == 0.0 {
                "0".to_string()
            } else {
                // Round away floating-point noise without discarding small values.
                format!("{n:.14e}").parse::<f64>().ok()?.to_string()
            };
            Calculation::Answer(value)
        }
        Ok(n) if !n.is_finite() => Calculation::Error("Result out of range"),
        Err(reason) => reason,
        _ => Calculation::Incomplete,
    })
}

struct Parser<'a>(&'a str);
impl Parser<'_> {
    fn take(&mut self, token: &str) -> bool {
        self.0 = self.0.trim_start();
        if let Some(rest) = self.0.strip_prefix(token) {
            self.0 = rest;
            true
        } else {
            false
        }
    }

    fn expression(&mut self, minimum: u8, depth: u8) -> Result<f64, Calculation> {
        if depth > 48 {
            return Err(Calculation::Error("Expression too complex"));
        }
        let mut left = if self.take("-") {
            -self.expression(3, depth + 1)?
        } else if self.take("+") {
            self.expression(3, depth + 1)?
        } else if self.take("pi") {
            std::f64::consts::PI
        } else {
            let sqrt = self.take("sqrt");
            if self.take("(") {
                let value = self.expression(0, depth + 1)?;
                if !self.take(")") {
                    return Err(Calculation::Incomplete);
                }
                if sqrt {
                    if value < 0.0 {
                        return Err(Calculation::Error("No real square root"));
                    }
                    value.sqrt()
                } else {
                    value
                }
            } else {
                if sqrt {
                    return Err(Calculation::Incomplete);
                }
                let end = self
                    .0
                    .find(|c: char| !c.is_ascii_digit() && c != '.')
                    .unwrap_or(self.0.len());
                let (number, rest) = self.0.split_at(end);
                self.0 = rest;
                number.parse::<f64>().map_err(|_| Calculation::Incomplete)?
            }
        };
        loop {
            if self.take("%") {
                left /= 100.;
                continue;
            }
            let Some(op) = self.0.as_bytes().first().copied() else {
                break;
            };
            let precedence = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' => 2,
                b'^' => 3,
                _ => break,
            };
            if precedence < minimum {
                break;
            }
            self.0 = &self.0[1..];
            let right = self.expression(precedence + u8::from(op != b'^'), depth + 1)?;
            left = match op {
                b'+' => left + right,
                b'-' => left - right,
                b'*' => left * right,
                b'/' if right == 0. => return Err(Calculation::Error("Cannot divide by zero")),
                b'/' => left / right,
                _ => left.powf(right),
            };
        }
        Ok(left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arithmetic() {
        for (query, value) in [
            ("2+3*4", "14"),
            ("= (12 + 8) × 15%", "3"),
            ("0.1+0.2", "0.3"),
            ("-2^2", "-4"),
            ("sqrt(81) ÷ 3", "3"),
            ("2^3^2", "512"),
        ] {
            assert_eq!(
                evaluate(query),
                Some(Calculation::Answer(value.into())),
                "{query}"
            );
        }
    }
    #[test]
    fn partial_and_search() {
        for query in ["code", "C++", "123", "/tmp", "file-2", "2025.pdf", "pi"] {
            assert_eq!(evaluate(query), None);
        }
        assert_eq!(evaluate("1+"), Some(Calculation::Incomplete));
        assert!(matches!(evaluate("1/0"), Some(Calculation::Error(_))));
    }
}
