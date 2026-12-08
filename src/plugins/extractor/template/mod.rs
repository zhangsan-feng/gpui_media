use serde_json::Value;
use std::collections::HashMap;

pub(crate) enum ExtractedDocument {
    Html(String),
    Json(Value),
}

pub(crate) struct ExtractedItem {
    pub(crate) source: String,
    pub(crate) name: String,
    pub(crate) image: String,
    #[cfg(test)]
    pub(crate) author: String,
    pub(crate) extra: HashMap<String, Value>,
    #[cfg(test)]
    pub(crate) raw: Option<Value>,
}

impl ExtractedItem {
    pub(crate) fn new(
        source: String,
        name: String,
        image: String,
        author: String,
        extra: HashMap<String, Value>,
        raw: Option<Value>,
    ) -> Self {
        // Audio recommendation tests consume these fields; video parsing does not.
        #[cfg(not(test))]
        let _ = (author, raw);
        Self {
            source,
            name,
            image,
            #[cfg(test)]
            author,
            extra,
            #[cfg(test)]
            raw,
        }
    }
}

pub(crate) mod css;
pub(crate) mod json;
pub(crate) mod regex;
