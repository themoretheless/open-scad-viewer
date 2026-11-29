// The browser and native host pass normalized fields to the same scorer.
fn length_penalty(value: &str, query: &str) -> usize {
    value
        .chars()
        .count()
        .saturating_sub(query.chars().count())
        .min(49)
}

fn token_score(tokens: &[&str], query: &[&str]) -> Option<usize> {
    let mut start = 0;
    let mut score = 0;
    for q in query {
        let (offset, penalty) = tokens[start..]
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                if t == q {
                    Some((i, 0))
                } else if t.starts_with(q) {
                    Some((i, 8 + length_penalty(t, q)))
                } else {
                    None
                }
            })
            .min_by_key(|(_, p)| *p)?;
        start += offset + 1;
        score += penalty + offset;
    }
    Some(score)
}

fn subsequence(value: &str, query: &str) -> Option<usize> {
    let mut search = query.chars().filter(|c| *c != ' ').peekable();
    let mut first = None;
    let mut prev = None;
    let mut gaps = 0;
    let mut consecutive = 0;
    for (i, c) in value.chars().filter(|c| *c != ' ').enumerate() {
        if Some(&c) != search.peek() {
            continue;
        }
        search.next();
        first.get_or_insert(i);
        if let Some(prev) = prev {
            let gap = i - prev - 1;
            gaps += gap;
            if gap == 0 {
                consecutive += 1;
            }
        }
        prev = Some(i);
        if search.peek().is_none() {
            return Some((first.unwrap() + gaps - consecutive.min(gaps)).min(99));
        }
    }
    None
}

// Banded optimal-string-alignment distance, including adjacent transpositions.
// Only three rows are retained regardless of token length.
fn distance(a: &str, b: &str, limit: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > limit {
        return None;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut older = prev.clone();
    let mut curr = vec![limit + 1; b.len() + 1];
    for i in 1..=a.len() {
        let start = i.saturating_sub(limit).max(1);
        let end = (i + limit).min(b.len());
        curr[0] = i;
        if start > 1 {
            curr[start - 1] = limit + 1;
        }
        if end < b.len() {
            curr[end + 1] = limit + 1;
        }
        for j in start..=end {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            curr[j] = (curr[j - 1] + 1).min(prev[j] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                curr[j] = curr[j].min(older[j - 2] + 1);
            }
        }
        std::mem::swap(&mut older, &mut prev);
        std::mem::swap(&mut prev, &mut curr);
    }
    (prev[b.len()] <= limit).then_some(prev[b.len()])
}

pub fn score(value: &str, query: &str) -> Option<usize> {
    if value == query {
        return Some(0);
    }
    if value.starts_with(query) {
        return Some(100 + length_penalty(value, query));
    }
    let tokens: Vec<_> = value.split_whitespace().collect();
    let qt: Vec<_> = query.split_whitespace().collect();
    if let Some(i) = tokens.iter().position(|v| *v == query) {
        return Some(200 + i);
    }
    if let Some(s) = token_score(&tokens, &qt) {
        return Some(240 + s);
    }
    if let Some(i) = value.find(query) {
        return Some(320 + value[..i].chars().count().min(40));
    }
    if let Some(s) = subsequence(value, query) {
        return Some(400 + s);
    }
    let mut fuzzy = 520;
    for q in qt {
        let limit = match q.chars().count() {
            0..=3 => return None,
            4..=6 => 1,
            _ => 2,
        };
        fuzzy += 12 * tokens.iter().filter_map(|v| distance(v, q, limit)).min()?;
    }
    Some(fuzzy)
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use std::cell::RefCell;
    thread_local! { static INPUT: RefCell<Vec<u8>> = const {RefCell::new(Vec::new())}; }
    #[no_mangle]
    pub extern "C" fn reserve(len: usize) -> *mut u8 {
        INPUT.with_borrow_mut(|buf| {
            buf.resize(len, 0);
            buf.as_mut_ptr()
        })
    }
    #[no_mangle]
    pub extern "C" fn rank(split: usize) -> i32 {
        INPUT
            .with_borrow(|buf| {
                let (value, query) = buf.split_at_checked(split)?;
                super::score(
                    std::str::from_utf8(value).ok()?,
                    std::str::from_utf8(query).ok()?,
                )
            })
            .and_then(|score| i32::try_from(score).ok())
            .unwrap_or(-1)
    }
}
