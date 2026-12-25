//! "Did you mean…?" hints for validation messages. The implementation lives in `ob-api` so that content
//! validation and script tooling share one copy.

pub use ob_api::{closest, edit_distance, hint};
