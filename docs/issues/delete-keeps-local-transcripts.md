# Deleting a chat keeps its cached transcript

**Open.** Recorded on 2026-11-30 at `2a5dff4` (0.2.8).

`remove` in `crates/store/src/conversations.rs` deletes the `conversations` and `local_titles` rows only. `prune_search` in `crates/store/src/search.rs` later drops the search chunks. Nothing deletes from `transcripts`, `summaries`, `judgments`, `deep_judgments` or `luna_judgments`.

Observed on Linux after `chatgpt delete` of 47 chats, a sync and daemon restarts: 47 transcripts, 6 summaries, 47 judgments, 7 deep judgments and 7 Luna judgments had no conversation. Search chunks and local titles had none left over.

Impact: someone who deletes a chat for privacy still has its full text in `chatgpt.db`. The [data reference](../reference/data.md#what-delete-leaves-on-disk) says so.

Decide whether the rows are kept on purpose. If not, `remove` could delete them in the same transaction, with one clean-up of existing rows.
