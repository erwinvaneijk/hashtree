// SPDX-License-Identifier: EUPL-1.2
use std::collections::HashMap;
use std::path::Path;

use path_clean::PathClean;

use crate::model::{DigestResult, DirHasherResult};
use crate::util::absolute_path;

pub struct IndexedRefEntry<'a> {
    pub path: &'a str,
    pub digests: &'a DigestResult,
}

pub type IndexedRefResult<'a> = HashMap<String, IndexedRefEntry<'a>>;

pub fn index_result_refs<'a>(
    result: &'a DirHasherResult,
    ignore_case: bool,
) -> IndexedRefResult<'a> {
    let mut indexed = IndexedRefResult::with_capacity(result.content.len());
    for (path, digests) in &result.content {
        let normalized = normalized_path_string(Path::new(path), ignore_case);
        indexed.insert(normalized, IndexedRefEntry { path, digests });
    }
    indexed
}

pub fn normalized_path_string(path: &Path, ignore_case: bool) -> String {
    let normalized = absolute_path(path).clean();

    let value = normalized.to_string_lossy().to_string();
    if ignore_case {
        value.to_ascii_lowercase()
    } else {
        value
    }
}
