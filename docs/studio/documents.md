# Answers from your documents

Three steps keep documents in PostgreSQL with pgvector - or in a vector database, or the run's own memory (see
[Vector databases](#vector-databases)) - and answer questions from them, showing what each answer rests on. The
templates *Keep documents for answers*, *Answer from your documents* and *Answer from documents kept in Qdrant* use
them.

| Step | What it does |
|---|---|
| **Split text** (`split_text`) | Cuts one text (`text`) or a list of documents (`documents`: texts, or records with `text`, `source` and `metadata`) into pieces of at most `size` characters (50 to 20,000; 1,000 unless it says): by `paragraphs` (the default), `sentences`, `markdown` headings (no piece crosses a heading; each keeps the headings it is under in its metadata) or `characters` (cut at a blank line, a line's end, a sentence's end or a space); or `tokens`, where `size` and `overlap` are in tokens and pieces hold whole words (a word longer than a piece is cut), each with its `tokens`. Tokens are estimated from the words, not counted with a model's vocabulary: against OpenAI's `cl100k_base` (its embedding models and GPT-4) the estimate came out 0 to 16% above the exact count on English, Markdown, YAML and code, and within 10% either side on German, French, Spanish, Russian, Chinese, Japanese, Korean, Hindi, Arabic and Greek; other models count somewhat differently, so leave room under a model's limit (`size: 450` for a 512-token one). `overlap` (up to half the size) begins each piece with the end of the one before. `format: html` reads a web page as text first. Each piece is `{id, source, position, text, start, end, metadata}` (and `tokens`, by tokens); `metadata` adds fields to every piece. Up to 2 MiB of text and 5,000 pieces a step. |
| **Vector store** (`vector_store`) | On a PostgreSQL credential and a `table` - or another `store` and its `collection`. `action: add` keeps `pieces` with their vectors - made by `embed_with` (an AI credential; its `embedding_model`, or the credential's), or given (`embeddings`, or each piece's own `embedding`); `create: true` makes the table and its indexes the first time; a document added again loses the pieces it no longer has (`replace: false` keeps them). `action: search` finds the `top_k` pieces (1 to 50, 5 unless it says) nearest a `query` (or a `vector`), only those whose metadata holds `filter`, at least `min_score`, reordered by a `rerank` model when it names one. `action: delete` removes every piece of a `source` (or a list of them). |
| **Ask your documents** (`ask_documents`) | Makes the `question` a vector, finds the nearest pieces as a search does (`top_k` 4 unless it says, `filter`, `min_score`, `rerank`), and has a model - `answer_with` (or the `embed_with` credential) and its `model` - answer from those passages alone, citing them as [1], [2]; `instructions` adds to what it is told. Its result: `text`, `answered`, `cited`, and `sources` - every passage it was found, with its document, place, score, whether it was given to the model (`used`) and whether the answer cited it (`cited`) - with `usage`, `transcript` and how long each part took. When nothing is found, no model is asked: the answer is `no_answer`. |

The table a store makes - or one made by hand the same way - is `id text PRIMARY KEY, source text, position integer,
content text, metadata jsonb, embedding vector(<dimensions>), updated_at timestamptz`, with an index on `source`, one
on `metadata` for filters, and an HNSW index on `embedding` for the store's `distance` (`cosine`, the default; `l2`;
`inner_product`).

- **No SQL from data.** The table's name is checked when the workflow is read (small letters, digits and `_`, with a
  schema before a `.`); every value - texts, vectors, filters, sources, the top-k - goes to the database as a
  parameter.
- **Scores are higher for nearer pieces:** the cosine similarity (1 - the cosine distance), the inner product, or
  1 / (1 + the Euclidean distance). With a rerank model, the score is its relevance, and the vector's is kept as
  `vector_score`.
- **Filters are exact.** A search with a filter compares every piece the filter matches (found through the metadata's
  index), so a narrow filter still finds its top-k; without one, the HNSW index finds the nearest, approximately, as
  pgvector does. Past 2,000 dimensions pgvector indexes no vector: the table is made without that index and searched
  exactly.
- **Reranking** goes to the AI credential's `<base_url>/rerank`, in the form services that rerank share (`{model,
  query, documents, top_n}`, answered with each passage's `relevance_score`). Of the services the studio lists,
  Together AI offers it (on a dedicated endpoint); a service without it answers 404, and the step says so.
- **Test and Preview.** A test run sends nothing: it shows the requests and the SQL it would send. A preview makes the
  vectors, searches and answers for real, and only shows what would add or delete.

## Vector databases

`store` names where a `vector_store` or `ask_documents` step keeps its pieces; without it, the store is the one its
credential's kind says (a `postgres` credential: PostgreSQL). Name it - the studio's *Kept in* always does - so that a
filter the store cannot express is refused when the workflow is read, not when it runs.

```yaml
- name: keep
  vector_store:
    action: add
    store: qdrant              # postgres, qdrant, weaviate, milvus, chroma, pinecone, redis, mongodb, memory
    credential: vectors        # a credential of the store's own kind
    collection: handbook       # PostgreSQL's is a table
    create: true               # made on first use, its vectors' width taken from the first pieces
    embed_with: model
    pieces: '{{ steps.split.pieces }}'
- name: find
  vector_store:
    action: search
    store: qdrant
    credential: vectors
    collection: handbook
    embed_with: model
    query: '{{ value.question }}'
    filter: { team: support, tags: [faq] }
```

Every store does the same: `add` (a piece added again by its id replaced; a document added again loses the pieces it
no longer has), `search` (the same `top_k`, `min_score`, `filter` and `rerank`), `delete` by document - with the same
result (`table` names the collection, beside `store`), the same bounds (5,000 pieces a step, 32 KiB a piece, 16 KiB
of metadata), and the same test and preview rules: a test run sends nothing and shows its first request; a preview
searches for real and shows what would write. A score means the same on every store - the cosine similarity, the
inner product, or 1 / (1 + the Euclidean distance) - and `distance` is pgvector's, whatever the store answered.

**Filters** are written once. A field given text, a number or true or false is equal to it; a field given a list
holds every one of its values (it is a list too, as `tags`); a field given a record is a field inside a field, on the
stores whose metadata keeps its shape. Each store is sent its own filter language:

| Store | Credential (`kind`: fields) | Where a piece is | A filter becomes |
|---|---|---|---|
| PostgreSQL | `postgres` | a row of `table` (above) | pgvector's `metadata @> $2` |
| Qdrant | `qdrant`: `url`, `api_key` | a point of `collection` (its id a UUID made from the piece's), payload `{piece_id, source, position, text, metadata}`, keyword indexes on `source` and `piece_id` | `must` conditions on `metadata.<field>` (`match`, or a range from a number to itself when it is not whole) |
| Weaviate | `weaviate`: `url`, `api_key` | an object of `collection` (Weaviate makes its first letter a capital), `vectorizer: none`, with `piece_id`, `piece_source`, `piece_position`, `piece_text`, `piece_metadata` and one property for each top field of the metadata | `where`: `Equal`, `ContainsAll` for a list, joined by `And`; no field inside a field |
| Milvus, Zilliz | `milvus`: `url`, `token` (`user:password`, or an API key), `database` | an entity of `collection`: `id`, `vector`, `source`, `position`, `text`, `metadata` (JSON) | `metadata["team"] == {v0}`, `json_contains_all(metadata["tags"], {v1})`, its values apart as `exprParams` (Milvus 2.5 and later) |
| Chroma | `chroma`: `url`, `api_key`, `tenant`, `database` | a record of `collection` (3 or more characters): its text the document, metadata `piece_source`, `piece_position`, `piece_metadata` and the top fields | `where`: `$eq`, `$contains` for each value of a list, joined by `$and`; no field inside a field |
| Pinecone | `pinecone`: `api_key`, `cloud`, `region` | a vector of the serverless index `collection`, in `namespace` when named; its text and own fields are metadata (`piece_text` ...), within Pinecone's 40 KB a record | `{field: {$eq: value}}` joined by `$and`; lists of text only; no field inside a field |
| Redis 8, Redis Stack | `redis` (the `redis` step's) | the hash `<index>:<piece id>`, its vector 32-bit floats, under the index `collection` (`FT.CREATE ... ON HASH`) | tags: one for each `field=value` of the metadata (the start of its SHA-256), asked as `@tags:{...}` before the KNN |
| MongoDB Atlas | `mongodb`: `url` (`mongodb+srv://...`), `username`, `password`, `auth_source`, `tls`, `ca` | a document of `database.collection`, `{_id, source, position, text, metadata, tags, embedding}`, with the vector search `index` (`vector_index` unless named) | `$vectorSearch`'s `filter` on `tags` (`team="sales"`), joined by `$and` |
| The run's memory | none (`store: memory`) | kept by the run alone, compared exactly | as PostgreSQL's |

- **Requests.** The web stores (Qdrant, Weaviate, Milvus, Chroma, Pinecone) are reached through the run's HTTP
  requests, Redis and MongoDB over their own protocols on the connections the storage steps open: this machine's own
  network is refused unless OpenDuct is started with `--allow-private-network` (a store on `localhost` needs it).
- **Making the collection.** `create: true` makes what holds the pieces when it is not there, for the first pieces'
  width and the step's `distance`: Qdrant's collection and its indexes; Weaviate's collection, with the first pieces'
  metadata fields matched whole; Milvus's collection, its index (`AUTOINDEX`) and loaded; Chroma's collection with its
  `hnsw` space; a Pinecone serverless index on the credential's `cloud` and `region` (`aws`, `us-east-1`), waited
  for until ready (up to 90 seconds); Redis's index (`HNSW`); MongoDB's collection and its vector search index, which
  Atlas builds in the background - a search right after may find nothing yet.
- **What a store says.** Pinecone does not say how many vectors a delete removed: `removed` and `deleted` are null
  there. Weaviate's searches use its search route (`/v1/search/<Collection>/near-vector`, Weaviate 1.39.8 and later)
  and a Weaviate without it is asked through GraphQL. MongoDB signs in with SCRAM-SHA-256 (users made with it, as
  Atlas's are); a `mongodb+srv` cluster's hosts and options come from DNS and must be in the cluster's own domain.
- **Limits of a store** are said when a piece is added: Atlas indexes at most 8,192 dimensions; Pinecone keeps 40 KB of
  metadata a vector; flat stores keep metadata names beginning `piece_` for their own.
- **`store: memory`** keeps pieces in the run itself: added by one step and searched by a later step of the same run,
  gone when the run ends - a run that waits and takes up again, or a workflow another runs, starts with none. For small
  sets and for trying a workflow out: at most 10,000 pieces (64 MiB) and 20 collections a run. A test run keeps and
  searches them too: nothing leaves the run.
