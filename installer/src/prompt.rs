use std::io::{self, Write};

use rootcause::prelude::*;

pub fn line(question: &str) -> Result<String, Report> {
    print!("{question} ");
    io::stdout().flush()?;
    let mut answer = String::new();
    if io::stdin().read_line(&mut answer)? == 0 {
        bail!("Entrée interrompue");
    }
    Ok(answer.trim().to_string())
}

/// Asks for a number from 1 to `len` and returns the matching index.
pub fn index(question: &str, len: usize) -> Result<usize, Report> {
    loop {
        if let Some(i) = parse_index(&line(question)?, len) {
            return Ok(i);
        }
        println!("Tape un nombre entre 1 et {len}.");
    }
}

pub fn parse_index(answer: &str, len: usize) -> Option<usize> {
    let n: usize = answer.trim().parse().ok()?;
    (1..=len).contains(&n).then(|| n - 1)
}

#[cfg(test)]
mod tests {
    use super::parse_index;

    #[test]
    fn index_stays_in_bounds() {
        assert_eq!(parse_index(" 2 ", 2), Some(1));
        assert_eq!(parse_index("0", 2), None);
        assert_eq!(parse_index("3", 2), None);
        assert_eq!(parse_index("x", 2), None);
    }
}
