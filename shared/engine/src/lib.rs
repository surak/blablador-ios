//! bla's agent engine, shared by bla and the desktop app: the message vocabulary and model seam (`llm`), what a tool
//! is (`tool`), forgiving tool-call parsing (`calls`), the file and search tools, context windows, compaction and the
//! OpenAI-compatible wire. Nothing here knows about a terminal or a window: each host supplies its own tools,
//! permissions and screen.
#![forbid(unsafe_code)]

pub mod calls;
pub mod compaction;
pub mod context;
pub mod files;
pub mod llm;
pub mod openai;
pub mod prompt;
pub mod search;
pub mod tool;
pub mod turn;
pub mod util;
