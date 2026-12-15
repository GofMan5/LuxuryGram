//! Pure-Rust full-text trigram search index (`tantivy` without `stopwords`,
//! `NgramTokenizer(3, 3, false)` + `LowerCaser` + `ReloadPolicy::Manual`) paired
//! with a `Rayon` parallel `icu_casemap` + `memchr` matcher for 1–2 char queries.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use icu_casemap::CaseMapper;
use luxurygram_domain::{
    AccountId, BoxFuture, DomainError, FullMsgId, MessageRecord, MsgId, PeerId, SearchIndexPort,
};
use memchr::memmem::Finder;
use parking_lot::{Mutex, RwLock};
use rayon::prelude::*;
use tantivy::collector::TopDocs;
use tantivy::directory::MmapDirectory;
use tantivy::query::{BooleanQuery, Occur, Query, TermQuery};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing,
    TextOptions, Value as _,
};
use tantivy::tokenizer::{LowerCaser, NgramTokenizer, TextAnalyzer};
use tantivy::{
    DocAddress, Index, IndexReader, IndexWriter, Order, ReloadPolicy, TantivyDocument, Term,
};

use crate::error::StorageError;

const TRIGRAM_TOKENIZER: &str = "luxury_trigram";
const WRITER_HEAP_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
struct SearchFields {
    doc_key: Field,
    account_id: Field,
    dialog_id: Field,
    msg_id: Field,
    body: Field,
}

#[derive(Debug, Clone)]
struct FoldedDocEntry {
    account_id: i64,
    dialog_id: i64,
    msg_id: i64,
    folded_body: String,
}

/// Pure-Rust substring & trigram search adapter implementing [`SearchIndexPort`].
///
/// Uses [`ReloadPolicy::Manual`] to prevent Windows `memmap2` segment lock conflicts
/// during active indexing commits.
pub struct TantivySearchIndex {
    index: Index,
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
    fields: SearchFields,
    folded_docs: RwLock<HashMap<(i64, i64, i64), FoldedDocEntry>>,
}

impl fmt::Debug for TantivySearchIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TantivySearchIndex")
            .field("cached_docs", &self.folded_docs.read().len())
            .finish_non_exhaustive()
    }
}

impl TantivySearchIndex {
    /// Opens or initializes a persistent `mmap`-backed `Tantivy` search index at `dir`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if directory creation, schema registration, writer/reader
    /// creation, or initial hydration fails.
    pub fn open_in_dir(dir: impl AsRef<Path>) -> Result<Self, StorageError> {
        let dir_ref = dir.as_ref();
        std::fs::create_dir_all(dir_ref).map_err(|e| StorageError::io("create tantivy dir", e))?;
        let mmap_dir = MmapDirectory::open(dir_ref).map_err(|e| StorageError::Search {
            context: "open mmap tantivy directory",
            message: e.to_string(),
        })?;
        let (schema, fields) = build_schema();
        let index = Index::open_or_create(mmap_dir, schema)
            .map_err(|e| StorageError::search("open_or_create tantivy index", &e))?;
        Self::from_index(index, fields)
    }

    /// Creates an ephemeral RAM-backed `Tantivy` search index for unit tests.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] if tokenizer registration or reader/writer setup fails.
    pub fn open_in_ram() -> Result<Self, StorageError> {
        let (schema, fields) = build_schema();
        let index = Index::create_in_ram(schema);
        Self::from_index(index, fields)
    }

    fn from_index(index: Index, fields: SearchFields) -> Result<Self, StorageError> {
        let ngram = NgramTokenizer::new(3, 3, false)
            .map_err(|e| StorageError::search("create NgramTokenizer(3, 3, false)", &e))?;
        let analyzer = TextAnalyzer::builder(ngram).filter(LowerCaser).build();
        index.tokenizers().register(TRIGRAM_TOKENIZER, analyzer);

        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()
            .map_err(|e| StorageError::search("create manual tantivy IndexReader", &e))?;

        let writer = index
            .writer(WRITER_HEAP_BYTES)
            .map_err(|e| StorageError::search("create tantivy IndexWriter", &e))?;

        let instance = Self {
            index,
            reader,
            writer: Mutex::new(writer),
            fields,
            folded_docs: RwLock::new(HashMap::new()),
        };
        instance.hydrate_folded_cache()?;
        Ok(instance)
    }

    /// Indexes or updates `messages` under `account` and explicitly reloads the manual reader.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on `Tantivy` document write, commit, or reload error.
    pub fn index_messages_sync(
        &self,
        account: AccountId,
        messages: &[MessageRecord],
    ) -> Result<(), StorageError> {
        if messages.is_empty() {
            return Ok(());
        }

        let casemap = CaseMapper::new();
        {
            let mut writer = self.writer.lock();
            for msg in messages {
                let doc_key = format_doc_key(account, msg.id);
                let _delete_op =
                    writer.delete_term(Term::from_field_text(self.fields.doc_key, &doc_key));

                let mut doc = TantivyDocument::new();
                doc.add_text(self.fields.doc_key, &doc_key);
                doc.add_i64(self.fields.account_id, account.get());
                doc.add_i64(self.fields.dialog_id, msg.id.peer.get());
                doc.add_i64(self.fields.msg_id, msg.id.msg.get());
                doc.add_text(self.fields.body, msg.text.as_str());

                let _add_op = writer
                    .add_document(doc)
                    .map_err(|e| StorageError::search("add tantivy document", &e))?;
            }

            let _opstamp = writer
                .commit()
                .map_err(|e| StorageError::search("commit tantivy index batch", &e))?;
        }

        self.reader
            .reload()
            .map_err(|e| StorageError::search("manual tantivy reader reload", &e))?;

        {
            let mut cache = self.folded_docs.write();
            for msg in messages {
                let folded = casemap.fold_string(msg.text.as_str()).into_owned();
                cache.insert(
                    (account.get(), msg.id.peer.get(), msg.id.msg.get()),
                    FoldedDocEntry {
                        account_id: account.get(),
                        dialog_id: msg.id.peer.get(),
                        msg_id: msg.id.msg.get(),
                        folded_body: folded,
                    },
                );
            }
        }

        Ok(())
    }

    /// Searches indexed messages for case-insensitive substring `query`.
    ///
    /// - Queries of 1–2 Unicode scalar chars bypass trigram indexing and scan the
    ///   Unicode case-folded cache in parallel using `Rayon` + `memchr::memmem`.
    /// - Queries of 3+ chars intersect trigram tokens in `Tantivy` and post-verify
    ///   contiguous folded substrings with `memchr`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError`] on query execution or segment reading errors.
    pub fn search_substrings_sync(
        &self,
        account: AccountId,
        dialog: Option<PeerId>,
        query: &str,
        limit: u16,
    ) -> Result<Vec<FullMsgId>, StorageError> {
        let target_limit = usize::from(limit);
        let trimmed = query.trim();
        if trimmed.is_empty() || target_limit == 0 {
            return Ok(Vec::new());
        }

        let casemap = CaseMapper::new();
        let folded_query = casemap.fold_string(trimmed).into_owned();
        if folded_query.is_empty() {
            return Ok(Vec::new());
        }

        if folded_query.chars().count() < 3 {
            return self.search_short_rayon(account, dialog, &folded_query, target_limit);
        }

        self.search_trigram_tantivy(account, dialog, trimmed, &folded_query, target_limit)
    }

    fn search_short_rayon(
        &self,
        account: AccountId,
        dialog: Option<PeerId>,
        folded_query: &str,
        limit: usize,
    ) -> Result<Vec<FullMsgId>, StorageError> {
        let account_raw = account.get();
        let dialog_raw = dialog.map(PeerId::get);
        let finder = Finder::new(folded_query.as_bytes());
        let cache = self.folded_docs.read();

        let mut matches: Vec<(i64, i64)> = cache
            .par_iter()
            .filter_map(|(_, entry)| {
                if entry.account_id != account_raw {
                    return None;
                }
                if let Some(target_dialog) = dialog_raw
                    && entry.dialog_id != target_dialog
                {
                    return None;
                }
                finder
                    .find(entry.folded_body.as_bytes())
                    .map(|_| (entry.dialog_id, entry.msg_id))
            })
            .collect();

        sort_and_convert_ids(&mut matches, limit)
    }

    fn search_trigram_tantivy(
        &self,
        account: AccountId,
        dialog: Option<PeerId>,
        raw_query: &str,
        folded_query: &str,
        limit: usize,
    ) -> Result<Vec<FullMsgId>, StorageError> {
        let Some(mut analyzer) = self.index.tokenizers().get(TRIGRAM_TOKENIZER) else {
            return Err(StorageError::Search {
                context: "resolve trigram tokenizer",
                message: "registered trigram tokenizer missing".to_owned(),
            });
        };

        let mut trigram_terms = Vec::new();
        let mut stream = analyzer.token_stream(raw_query);
        while stream.advance() {
            let token_text = stream.token().text.as_str();
            trigram_terms.push(Term::from_field_text(self.fields.body, token_text));
        }

        if trigram_terms.is_empty() {
            return self.search_short_rayon(account, dialog, folded_query, limit);
        }

        let mut clauses: Vec<(Occur, Box<dyn Query>)> =
            Vec::with_capacity(trigram_terms.len().saturating_add(2));
        clauses.push((
            Occur::Must,
            Box::new(TermQuery::new(
                Term::from_field_i64(self.fields.account_id, account.get()),
                IndexRecordOption::Basic,
            )),
        ));
        if let Some(peer) = dialog {
            clauses.push((
                Occur::Must,
                Box::new(TermQuery::new(
                    Term::from_field_i64(self.fields.dialog_id, peer.get()),
                    IndexRecordOption::Basic,
                )),
            ));
        }
        for term in trigram_terms {
            clauses.push((
                Occur::Must,
                Box::new(TermQuery::new(term, IndexRecordOption::Basic)),
            ));
        }

        let bool_query = BooleanQuery::new(clauses);
        let candidate_cap = limit.saturating_mul(8).max(64);
        let searcher = self.reader.searcher();
        let top_docs: Vec<(Option<i64>, DocAddress)> = searcher
            .search(
                &bool_query,
                &TopDocs::with_limit(candidate_cap).order_by_fast_field("msg_id", Order::Desc),
            )
            .map_err(|e| StorageError::search("tantivy trigram search", &e))?;

        let casemap = CaseMapper::new();
        let finder = Finder::new(folded_query.as_bytes());
        let mut seen = HashSet::new();
        let mut verified = Vec::new();

        for (_, addr) in top_docs {
            let doc: TantivyDocument = searcher
                .doc(addr)
                .map_err(|e| StorageError::search("read matched tantivy document", &e))?;
            let Some(doc_dialog) = doc
                .get_first(self.fields.dialog_id)
                .and_then(|v| v.as_i64())
            else {
                continue;
            };
            let Some(doc_msg) = doc.get_first(self.fields.msg_id).and_then(|v| v.as_i64()) else {
                continue;
            };
            let body_text = doc
                .get_first(self.fields.body)
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let folded_body = casemap.fold_string(body_text);
            if finder.find(folded_body.as_bytes()).is_some() && seen.insert((doc_dialog, doc_msg)) {
                verified.push((doc_dialog, doc_msg));
            }
        }

        sort_and_convert_ids(&mut verified, limit)
    }

    fn hydrate_folded_cache(&self) -> Result<(), StorageError> {
        let casemap = CaseMapper::new();
        let searcher = self.reader.searcher();
        let mut cache = self.folded_docs.write();
        cache.clear();

        for (seg_idx, segment_reader) in searcher.segment_readers().iter().enumerate() {
            let seg_ord = u32::try_from(seg_idx).map_err(|_| StorageError::Search {
                context: "hydrate folded cache",
                message: "segment ordinal overflow".to_owned(),
            })?;
            for doc_id in 0..segment_reader.max_doc() {
                if segment_reader.is_deleted(doc_id) {
                    continue;
                }
                let addr = DocAddress::new(seg_ord, doc_id);
                let doc: TantivyDocument = searcher
                    .doc(addr)
                    .map_err(|e| StorageError::search("hydrate segment document", &e))?;
                let Some(acc) = doc
                    .get_first(self.fields.account_id)
                    .and_then(|v| v.as_i64())
                else {
                    continue;
                };
                let Some(dlg) = doc
                    .get_first(self.fields.dialog_id)
                    .and_then(|v| v.as_i64())
                else {
                    continue;
                };
                let Some(msg) = doc.get_first(self.fields.msg_id).and_then(|v| v.as_i64()) else {
                    continue;
                };
                let body = doc
                    .get_first(self.fields.body)
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                cache.insert(
                    (acc, dlg, msg),
                    FoldedDocEntry {
                        account_id: acc,
                        dialog_id: dlg,
                        msg_id: msg,
                        folded_body: casemap.fold_string(body).into_owned(),
                    },
                );
            }
        }

        Ok(())
    }
}

impl SearchIndexPort for TantivySearchIndex {
    fn index_messages(
        &self,
        account: AccountId,
        messages: &[MessageRecord],
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        let res = self
            .index_messages_sync(account, messages)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }

    fn search_substrings(
        &self,
        account: AccountId,
        dialog: Option<PeerId>,
        query: &str,
        limit: u16,
    ) -> BoxFuture<'_, Result<Vec<FullMsgId>, DomainError>> {
        let res = self
            .search_substrings_sync(account, dialog, query, limit)
            .map_err(StorageError::into_domain_error);
        Box::pin(async move { res })
    }
}

/// Shared handle convenience alias.
pub type SharedSearchIndex = Arc<TantivySearchIndex>;

fn build_schema() -> (Schema, SearchFields) {
    let mut builder = Schema::builder();
    let doc_key = builder.add_text_field("doc_key", STRING | STORED);
    let account_id = builder.add_i64_field("account_id", INDEXED | STORED);
    let dialog_id = builder.add_i64_field("dialog_id", INDEXED | STORED);
    let msg_id = builder.add_i64_field("msg_id", INDEXED | STORED | FAST);

    let text_indexing = TextFieldIndexing::default()
        .set_tokenizer(TRIGRAM_TOKENIZER)
        .set_index_option(IndexRecordOption::WithFreqsAndPositions);
    let body_options = TextOptions::default()
        .set_indexing_options(text_indexing)
        .set_stored();
    let body = builder.add_text_field("body", body_options);

    let schema = builder.build();
    let fields = SearchFields {
        doc_key,
        account_id,
        dialog_id,
        msg_id,
        body,
    };
    (schema, fields)
}

fn format_doc_key(account: AccountId, id: FullMsgId) -> String {
    format!("{}:{}:{}", account.get(), id.peer.get(), id.msg.get())
}

fn sort_and_convert_ids(
    pairs: &mut Vec<(i64, i64)>,
    limit: usize,
) -> Result<Vec<FullMsgId>, StorageError> {
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    pairs.truncate(limit);
    pairs
        .iter()
        .map(|&(dlg_raw, msg_raw)| {
            Ok(FullMsgId::new(
                PeerId::try_new(dlg_raw)?,
                MsgId::try_new(msg_raw)?,
            ))
        })
        .collect()
}
