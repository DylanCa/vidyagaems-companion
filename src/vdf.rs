// Steam's KeyValues files, the two ways Steam writes them:
//   - text (localconfig.vdf, libraryfolders.vdf, appmanifest_*.acf):  "key" "value"  and  "key" { … }
//   - binary (appcache/stats/*.bin): a type byte, a key ending in 0, then the value; 0x08 closes a map
//     In appcache/appinfo the key is a number instead: its place in the file's list of keys
// Both are read into the same tree. Keys keep their case; `get` ignores it, like Steam does.

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Str(String),
    Int(i64),
    Float(f32),
    Map(Vec<(String, Node)>),
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Map(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            _ => None,
        }
    }
    /// A path of keys, one map inside the other
    pub fn at(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |n, k| n.get(k))
    }
    pub fn entries(&self) -> &[(String, Node)] {
        match self {
            Node::Map(items) => items,
            _ => &[],
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            Node::Str(s) => Some(s),
            _ => None,
        }
    }
    /// A number, whether it was written as one or as text (text files only have text)
    pub fn int(&self) -> Option<i64> {
        match self {
            Node::Int(n) => Some(*n),
            Node::Float(f) => Some(*f as i64),
            Node::Str(s) => s.trim().parse().ok(),
            Node::Map(_) => None,
        }
    }
}

// ---- text ----

pub fn parse_text(src: &str) -> Node {
    let mut t = Tokens { s: src.as_bytes(), i: 0 };
    Node::Map(text_map(&mut t, false))
}

struct Tokens<'a> {
    s: &'a [u8],
    i: usize,
}

enum Tok {
    Open,
    Close,
    Word(String),
}

impl Tokens<'_> {
    fn next(&mut self) -> Option<Tok> {
        loop {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            if self.s[self.i..].starts_with(b"//") {
                while self.i < self.s.len() && self.s[self.i] != b'\n' {
                    self.i += 1;
                }
                continue;
            }
            break;
        }
        let c = *self.s.get(self.i)?;
        self.i += 1;
        match c {
            b'{' => Some(Tok::Open),
            b'}' => Some(Tok::Close),
            b'"' => {
                let mut out = Vec::new();
                while let Some(&c) = self.s.get(self.i) {
                    self.i += 1;
                    match c {
                        b'"' => break,
                        b'\\' => {
                            let e = self.s.get(self.i).copied().unwrap_or(b'\\');
                            self.i += 1;
                            out.push(match e {
                                b'n' => b'\n',
                                b't' => b'\t',
                                other => other,
                            });
                        }
                        _ => out.push(c),
                    }
                }
                Some(Tok::Word(String::from_utf8_lossy(&out).into_owned()))
            }
            _ => {
                let start = self.i - 1;
                while self.i < self.s.len() && !self.s[self.i].is_ascii_whitespace() && !b"{}\"".contains(&self.s[self.i]) {
                    self.i += 1;
                }
                Some(Tok::Word(String::from_utf8_lossy(&self.s[start..self.i]).into_owned()))
            }
        }
    }
}

fn text_map(t: &mut Tokens, nested: bool) -> Vec<(String, Node)> {
    let mut items = Vec::new();
    loop {
        let key = match t.next() {
            Some(Tok::Word(w)) => w,
            Some(Tok::Close) if nested => return items,
            None => return items,
            _ => continue,
        };
        // [$WIN32]-style conditions sit after a value: skip them
        if key.starts_with('[') && key.ends_with(']') {
            continue;
        }
        match t.next() {
            Some(Tok::Open) => items.push((key, Node::Map(text_map(t, true)))),
            Some(Tok::Word(v)) => items.push((key, Node::Str(v))),
            Some(Tok::Close) if nested => return items,
            _ => return items,
        }
    }
}

// ---- binary ----

pub fn parse_binary(b: &[u8]) -> Option<Node> {
    Some(Node::Map(bin_map(b, &mut 0, 0, None)?))
}
/// Keys as numbers, into this list
pub fn parse_keyed(b: &[u8], keys: &[String]) -> Option<Node> {
    Some(Node::Map(bin_map(b, &mut 0, 0, Some(keys))?))
}

pub fn cstr(b: &[u8], i: &mut usize) -> Option<String> {
    let end = b.get(*i..)?.iter().position(|&c| c == 0)? + *i;
    let s = String::from_utf8_lossy(&b[*i..end]).into_owned();
    *i = end + 1;
    Some(s)
}

fn take<const N: usize>(b: &[u8], i: &mut usize) -> Option<[u8; N]> {
    let v: [u8; N] = b.get(*i..*i + N)?.try_into().ok()?;
    *i += N;
    Some(v)
}

fn bin_map(b: &[u8], i: &mut usize, depth: usize, keys: Option<&[String]>) -> Option<Vec<(String, Node)>> {
    if depth > 64 {
        return None;
    }
    let mut items = Vec::new();
    loop {
        let Some(&kind) = b.get(*i) else { return Some(items) }; // the file may end without its last 0x08
        *i += 1;
        if kind == 0x08 || kind == 0x0B {
            return Some(items);
        }
        let key = match keys {
            Some(k) => k.get(u32::from_le_bytes(take::<4>(b, i)?) as usize)?.clone(),
            None => cstr(b, i)?,
        };
        let value = match kind {
            0x00 => Node::Map(bin_map(b, i, depth + 1, keys)?),
            0x01 => Node::Str(cstr(b, i)?),
            0x02 | 0x04 | 0x06 => Node::Int(i32::from_le_bytes(take::<4>(b, i)?) as i64),
            0x03 => Node::Float(f32::from_le_bytes(take::<4>(b, i)?)),
            0x05 => {
                // UTF-16, ends with two zero bytes
                let mut units = Vec::new();
                loop {
                    let u = u16::from_le_bytes(take::<2>(b, i)?);
                    if u == 0 {
                        break;
                    }
                    units.push(u);
                }
                Node::Str(String::from_utf16_lossy(&units))
            }
            0x07 => Node::Int(u64::from_le_bytes(take::<8>(b, i)?) as i64),
            0x0A => Node::Int(i64::from_le_bytes(take::<8>(b, i)?)),
            _ => return None, // a type we don't know: stop rather than read garbage
        };
        items.push((key, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text() {
        let n = parse_text(
            "\"UserLocalConfigStore\"\n{\n\t\"Software\" { \"Valve\" { \"Steam\" { \"apps\" {\n\t\"620\" { \"LastPlayed\" \"1700000000\" \"Playtime\" \"95\" }\n} } } }\n// note\n\t\"x\" \"a \\\"b\\\"\" [$WIN32]\n}",
        );
        let app = n.at(&["UserLocalConfigStore", "Software", "valve", "Steam", "Apps", "620"]).unwrap();
        assert_eq!(app.get("playtime").and_then(Node::int), Some(95));
        assert_eq!(n.at(&["UserLocalConfigStore", "x"]).and_then(Node::str), Some("a \"b\""));
    }

    #[test]
    fn binary() {
        let mut b = vec![0x00];
        b.extend(b"cache\0");
        b.push(0x02);
        b.extend(b"crc\0");
        b.extend(7i32.to_le_bytes());
        b.push(0x01);
        b.extend(b"name\0ACH_1\0");
        b.extend([0x08, 0x08]);
        let n = parse_binary(&b).unwrap();
        assert_eq!(n.at(&["cache", "crc"]).and_then(Node::int), Some(7));
        assert_eq!(n.at(&["cache", "name"]).and_then(Node::str), Some("ACH_1"));
    }
}
