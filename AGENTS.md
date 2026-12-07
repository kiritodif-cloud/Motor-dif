# Instructions for AI Agents Working on Motor-dif

Before inspecting engine Rust source code to write Lua scripts, author scenes, or build gameplay:
1. Consult the MCP tool `get_engine_docs` (or read `AGENT_GUIDE.md`). It contains compact, verified API signatures and schemas for all engine subsystems (`lua_core`, `lua_ui`, `lua_vfx_audio`, `lua_ai_rig`, `scene_json`).
2. Use procedural forges (`forge_create_model`, `forge_create_texture`, `forge_create_music`, `forge_generate_terrain`, `forge_generate_dungeon`, `forge_spawn_vfx`) for instant asset generation.
3. Rapid iteration loop via MCP at `http://127.0.0.1:3030/mcp`:
   - Edit or generate scenes in `assets/` and scripts in `assets/scripts/`.
   - Control runtime mode: `set_play_mode({ mode: "play" })`.
   - Verify execution and catch errors: `get_console_logs({ filter: "error" })` or `get_engine_logs`.
   - Inspect visually: `capture_viewport` (returns Base64 PNG).
4. Launching the engine visibly on Windows:
   - Do **not** invoke `.\target\release\motor_dif.exe` (or `cargo run`) directly inside a background/headless agent shell, because it can inherit a hidden window state (`MainWindowHandle = 0`) where the user cannot see the window.
   - Always launch it with `Start-Process`:
     `Start-Process -FilePath "$PWD\target\release\motor_dif.exe" -WorkingDirectory "$PWD"`
   - Before rebuilding with `cargo build --release`, check/close any running `motor_dif` process so Windows does not fail with `os error 5` (Access Denied).
5. Multi-angle 3D model verification:
   - Whenever creating or modifying 3D models (`forge_create_model`, `forge_bake_glb`, `modeler_mesh_op`), inspect **multiple camera angles** (Front, Side 90°, and 3/4 via `set_camera` + `capture_viewport`, or `forge_capture_turnaround`) to catch UV seams, floating parts, joint gaps, and silhouette issues before finishing.
6. Custom icons for exported/standalone apps:
   - Never hardcode a project's `.ico` in `build.rs` or `Cargo.toml` so the default `motor_dif.exe` editor binary stays clean.
   - To embed a Windows `.exe` icon and Task Manager name for a standalone app, set `MOTOR_DIF_APP_ICON=path/to/icon.ico` and `MOTOR_DIF_APP_NAME="App Name"` during `cargo build --release`, then rebuild normally without the env vars to keep `motor_dif.exe` clean. Standalone builds automatically load `assets/icon.png` for the runtime window/taskbar icon.
