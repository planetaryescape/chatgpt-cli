# Expired Firefox cookies count as valid

**Open.** Recorded on 2026-11-30 at `2a5dff4` (0.2.8).

`read_firefox_cookies` in `crates/chatgpt/src/cookies/firefox.rs` keeps a cookie when `expiry = 0 or expiry > ?3`, where `?3` is the current time in seconds. Firefox 158 on Linux (cookie schema 17) stores `expiry` in milliseconds: all 24 cookies in a fresh profile were between 1796072173148 and 1830631274132, when the time in seconds was 1796077597.

Impact: every millisecond value is larger than the time in seconds, so the filter passes expired cookies. An expired ChatGPT session then fails at the request and not at the cookie read. Not reproduced with a signed-in session.

Fix: compare in the unit the schema version uses, and cover both in the fixtures.
