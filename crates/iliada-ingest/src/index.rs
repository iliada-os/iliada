//! The Debian `Packages` index for one suite/architecture.
//!
//! Integrity: package `.deb`s are verified against the SHA-256 recorded here.
//! The index itself is fetched over HTTPS. Verifying the OpenPGP-signed
//! `InRelease` chain (and the `Packages.xz` hash it lists) is a Phase 2 item;
//! until then the trust root is the TLS connection to the mirror.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};

use crate::control::{for_each_field, paragraphs, parse_relations};
use crate::deb::decompress_xz;
use crate::fetch::Fetcher;

#[derive(Debug, Clone)]
pub struct IndexEntry {
    pub name: String,
    pub version: String,
    pub filename: String,
    pub sha256: String,
    pub depends: Vec<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct IndexLocation {
    pub mirror: String,
    pub suite: String,
    pub components: Vec<String>,
    pub arch: String,
}

/// A piece of [`PackageIndex::text`].
#[derive(Debug, Clone, Copy)]
struct Span(u32, u32);

#[derive(Debug, Clone, Copy)]
struct Packed {
    name: Span,
    version: Span,
    filename: Span,
    sha256: Span,
    /// Pre-Depends, then Depends, as written.
    depends: Span,
}

/// Debian's index has some 70,000 packages. They are kept as one text with
/// positions into it, not as hundreds of thousands of small strings: a
/// quarter of the memory, and all of it goes back to the system when the
/// index is dropped (scattered small strings would stay with the process).
#[derive(Debug, Default)]
pub struct PackageIndex {
    mirror: String,
    text: String,
    entries: Vec<Packed>,
    /// Entries in name order, for lookups.
    by_name: Vec<u32>,
    /// (virtual package, entry that provides it), in name order.
    provides: Vec<(Span, u32)>,
}

impl PackageIndex {
    pub fn parse(text: &str, mirror: &str) -> Self {
        let mut idx = Self { mirror: mirror.trim_end_matches('/').to_owned(), ..Default::default() };
        idx.add(text);
        idx.finish();
        idx
    }

    fn push(&mut self, s: &str) -> Span {
        let start = self.text.len();
        self.text.push_str(s);
        Span(start as u32, self.text.len() as u32)
    }

    fn str(&self, s: Span) -> &str {
        &self.text[s.0 as usize..s.1 as usize]
    }

    fn add(&mut self, text: &str) {
        for para in paragraphs(text) {
            let (mut name, mut version, mut filename, mut sha256) = (None, None, None, None);
            let (mut depends, mut pre, mut provides) = (String::new(), String::new(), String::new());
            for_each_field(para, |k, v| match k {
                "Package" => name = Some(v),
                "Version" => version = Some(v),
                "Filename" => filename = Some(v),
                "SHA256" => sha256 = Some(v),
                "Depends" => depends = v,
                "Pre-Depends" => pre = v,
                "Provides" => provides = v,
                _ => {}
            });
            let (Some(name), Some(version), Some(filename), Some(sha256)) = (name, version, filename, sha256) else {
                continue;
            };
            let at = self.entries.len() as u32;
            for group in parse_relations(&provides) {
                for virt in group {
                    let v = self.push(&virt);
                    self.provides.push((v, at));
                }
            }
            let deps = if pre.is_empty() || depends.is_empty() { pre + &depends } else { pre + ", " + &depends };
            let packed = Packed {
                name: self.push(&name),
                version: self.push(&version),
                filename: self.push(&filename),
                sha256: self.push(&sha256),
                depends: self.push(&deps),
            };
            self.entries.push(packed);
        }
    }

    /// Sorts the lookup tables (after every [`Self::add`]).
    fn finish(&mut self) {
        let mut by_name: Vec<u32> = (0..self.entries.len() as u32).collect();
        // Stable: the first entry of a name wins, as before.
        by_name.sort_by(|&a, &b| self.str(self.entries[a as usize].name).cmp(self.str(self.entries[b as usize].name)));
        by_name.dedup_by(|a, b| self.str(self.entries[*a as usize].name) == self.str(self.entries[*b as usize].name));
        self.by_name = by_name;
        let mut provides = std::mem::take(&mut self.provides);
        provides.sort_by(|a, b| self.str(a.0).cmp(self.str(b.0)));
        self.provides = provides;
        self.text.shrink_to_fit();
        self.entries.shrink_to_fit();
        self.by_name.shrink_to_fit();
        self.provides.shrink_to_fit();
    }

    fn find(&self, name: &str) -> Option<&Packed> {
        let i = self.by_name.binary_search_by(|&e| self.str(self.entries[e as usize].name).cmp(name)).ok()?;
        Some(&self.entries[self.by_name[i] as usize])
    }

    fn entry(&self, p: &Packed) -> IndexEntry {
        IndexEntry {
            name: self.str(p.name).to_owned(),
            version: self.str(p.version).to_owned(),
            filename: self.str(p.filename).to_owned(),
            sha256: self.str(p.sha256).to_owned(),
            depends: parse_relations(self.str(p.depends)),
        }
    }

    /// Look up a real package, falling back to the first provider of a virtual one.
    pub fn get(&self, name: &str) -> Option<IndexEntry> {
        let p = self.find(name).or_else(|| {
            let first = self.provides.partition_point(|(v, _)| self.str(*v) < name);
            self.provides[first..]
                .iter()
                .take_while(|(v, _)| self.str(*v) == name)
                .find_map(|&(_, e)| self.find(self.str(self.entries[e as usize].name)))
        })?;
        Some(self.entry(p))
    }

    /// The newest of a package that is listed in many versions, as a maker's
    /// own list does.
    pub fn newest(&self, name: &str) -> Option<IndexEntry> {
        let all = self.entries.iter().filter(|p| self.str(p.name) == name);
        all.max_by(|a, b| compare_versions(self.str(a.version), self.str(b.version))).map(|p| self.entry(p))
    }

    pub fn url_for(&self, e: &IndexEntry) -> String {
        format!("{}/{}", self.mirror, e.filename)
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// Download (or reuse a <24h old cached copy of) `Packages.xz` for every
    /// component and merge them.
    pub async fn load(fetcher: &Fetcher, cache_dir: &Path, loc: &IndexLocation) -> Result<Self> {
        let mut idx = Self { mirror: loc.mirror.trim_end_matches('/').to_owned(), ..Default::default() };
        let dir = cache_dir.join("indexes");
        tokio::fs::create_dir_all(&dir).await?;
        for component in &loc.components {
            let url = format!("{}/dists/{}/{}/binary-{}/Packages.xz", idx.mirror, loc.suite, component, loc.arch);
            let cache: PathBuf = dir.join(format!("{}_{}_{}_Packages.xz", loc.suite, component, loc.arch));
            let xz = match fresh(&cache, Duration::from_secs(24 * 3600)).await {
                Some(bytes) => bytes,
                None => {
                    tracing::info!(%url, "downloading package index");
                    let f = fetcher.fetch(&url).await.with_context(|| format!("fetching index {url}"))?;
                    tokio::fs::write(&cache, &f.bytes).await?;
                    f.bytes
                }
            };
            let text = tokio::task::spawn_blocking(move || decompress_xz(&xz, 2 << 30)).await??;
            idx.add(&String::from_utf8_lossy(&text));
        }
        idx.finish();
        tracing::info!(packages = idx.len(), suite = %loc.suite, arch = %loc.arch, "package index ready");
        Ok(idx)
    }
}

/// Debian's order of versions: the epoch, then text and numbers in turn, with
/// numbers by value and `~` before anything, even the end.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    fn epoch(v: &str) -> (u64, &str) {
        v.split_once(':').and_then(|(e, rest)| Some((e.parse().ok()?, rest))).unwrap_or((0, v))
    }
    fn weight(c: Option<char>) -> i32 {
        match c {
            Some('~') => -1,
            None | Some('0'..='9') => 0,
            Some(c) if c.is_ascii_alphabetic() => c as i32,
            Some(c) => c as i32 + 256,
        }
    }
    fn number(s: &str) -> (&str, &str) {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        (s[..end].trim_start_matches('0'), &s[end..])
    }
    let ((ea, mut a), (eb, mut b)) = (epoch(a), epoch(b));
    let mut order = ea.cmp(&eb);
    while order == Ordering::Equal && !(a.is_empty() && b.is_empty()) {
        let digit = |s: &str| s.chars().next().is_none_or(|c| c.is_ascii_digit());
        if digit(a) && digit(b) {
            let ((x, rest_a), (y, rest_b)) = (number(a), number(b));
            order = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
            (a, b) = (rest_a, rest_b);
        } else {
            let (x, y) = (a.chars().next(), b.chars().next());
            order = weight(x).cmp(&weight(y));
            // The same weight here is the same sign.
            if order == Ordering::Equal {
                (a, b) = (&a[x.map_or(0, char::len_utf8)..], &b[y.map_or(0, char::len_utf8)..]);
            }
        }
    }
    order
}

async fn fresh(path: &Path, max_age: Duration) -> Option<Vec<u8>> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    let age = SystemTime::now().duration_since(meta.modified().ok()?).ok()?;
    if age > max_age {
        return None;
    }
    tokio::fs::read(path).await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "Package: jq\nVersion: 1.7.1-6\nDepends: libjq1 (= 1.7.1-6), libc6 (>= 2.34)\nFilename: pool/main/j/jq/jq_1.7.1-6_arm64.deb\nSHA256: aa\nDescription: x\n more\n\nPackage: libonig5\nVersion: 6.9.9-1\nProvides: libonig\nFilename: pool/main/libo/libonig/libonig5_6.9.9-1_arm64.deb\nSHA256: bb\n";

    #[test]
    fn versions_are_ordered_as_debian_orders_them() {
        for (older, newer) in [
            ("8.9.0", "8.39.3"),
            ("8.39.2", "8.39.3"),
            ("5.11.0~beta.3", "5.11.0"),
            ("5.11.0", "5.11.0-1"),
            ("1.0", "1.0a"),
            ("1.0a", "1.0+b1"),
            ("9.0", "1:1.0"),
            ("1.9", "1.10"),
        ] {
            assert_eq!(compare_versions(older, newer), Ordering::Less, "{older} < {newer}");
            assert_eq!(compare_versions(newer, older), Ordering::Greater, "{newer} > {older}");
        }
        for (a, b) in [("1.0", "1.0"), ("0:1.0", "1.0"), ("1.01", "1.1"), ("", "")] {
            assert_eq!(compare_versions(a, b), Ordering::Equal, "{a} = {b}");
        }
    }

    #[test]
    fn parses_and_resolves_virtuals() {
        let idx = PackageIndex::parse(SAMPLE, "https://deb.debian.org/debian/");
        assert_eq!(idx.len(), 2);
        let jq = idx.get("jq").unwrap();
        assert_eq!(jq.depends, vec![vec!["libjq1".to_string()], vec!["libc6".to_string()]]);
        assert_eq!(idx.url_for(&jq), "https://deb.debian.org/debian/pool/main/j/jq/jq_1.7.1-6_arm64.deb");
        assert_eq!(idx.get("libonig").unwrap().name, "libonig5");
        assert!(idx.get("nothing").is_none());
    }

    #[test]
    fn the_first_of_a_name_wins_and_pre_depends_come_first() {
        let text = "Package: b\nVersion: 2\nPre-Depends: dpkg\nDepends: libc6\nFilename: b2\nSHA256: 22\n\n\
                    Package: a\nVersion: 1\nProvides: virt\nFilename: a1\nSHA256: 11\n\n\
                    Package: b\nVersion: 3\nFilename: b3\nSHA256: 33\n\n\
                    Package: c\nVersion: 1\nProvides: virt\nFilename: c1\nSHA256: 44\n";
        let idx = PackageIndex::parse(text, "https://m");
        assert_eq!(idx.len(), 3);
        let b = idx.get("b").unwrap();
        assert_eq!((b.version.as_str(), b.filename.as_str(), b.sha256.as_str()), ("2", "b2", "22"));
        assert_eq!(b.depends, vec![vec!["dpkg".to_string()], vec!["libc6".to_string()]]);
        assert!(idx.get("a").unwrap().depends.is_empty());
        // The first package that provides it.
        assert_eq!(idx.get("virt").unwrap().name, "a");
    }
}
