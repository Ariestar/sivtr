pub mod expand;
pub mod index;
pub mod model;
pub mod refs;

pub use expand::{expand_source, resolve_scope_token};
pub use index::WorkRecordIndex;
pub use model::{
    agent_parts, chat_turn_ranges, format_shell_action, format_work_part, output_blocks_text,
    record_identity, MessageRole, Projection, ProjectionSlice, RecordText, RecordTextMode,
    WorkActionStatus, WorkActor, WorkContent, WorkContentBlock, WorkOutcome, WorkPart,
    WorkPartBody, WorkPartKind, WorkRecord, WorkSessionRef, WorkStatus, WorkTarget, WorkTime,
    RECORD_SCHEMA_VERSION,
};
pub use refs::{
    global_session_id, global_session_id_for, normalize_scope_name, WorkAt, WorkPath, WorkRef,
    WorkRefSelector, WorkScope,
};
