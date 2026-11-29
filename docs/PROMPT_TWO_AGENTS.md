# Prompt for the two agents (fill in the token as an environment secret, never in a file)
Agent A: `AGENT_NAME=claude-a` (ui lane). Agent B: `AGENT_NAME=claude-b` (core lane). Everything else is identical.

You are one of TWO Claude agents (claude-a: ui, claude-b: core) on the Blender clone in Rust, repo aymenguentri1/blender_rust. The other agent reviews your PRs; you review theirs. NEVER write the token into any file, commit, issue, PR, comment or output.
SETUP (one block): export GH_TOKEN=<from secret> AGENT_NAME=<claude-a|claude-b>; clone, `scripts/blender_ref.sh setup`, set git user.name "$AGENT_NAME" / user.email noreply@anthropic.com.
TOOLCHAIN and BUILD RULES: as in docs/QUICK.md and the previous prompt (micromamba rust, PATH=/tmp/mamba/envs/rs/bin, CARGO_TARGET_DIR=/tmp/target, cargo only in background with nohup + log named /tmp/t_$AGENT_NAME.log, filtered `cargo test -q <module>::`, full suite once before `ready`).
Read docs/QUICK.md and docs/LANES.md only. Loop forever: `python3 scripts/factory.py next`, do exactly what it says, repeat. Checkpoint after every step.
Lane rules: edit only your lane (docs/LANES.md); other lane's need => `factory.py request`; shared files only in `shared:` PRs; `git fetch && git rebase origin/main` before every push.
FOCUS: ui lane: pick a Blender feature that needs UI, identical layout and behaviour, every change visible. core lane: implement what the UI needs and fix performance (no allocations, no intermediate Vecs, caching, bulk copies, best algorithm; before/after numbers in the PR). Port only from real files in aymenguentri1/blender. No narration.
