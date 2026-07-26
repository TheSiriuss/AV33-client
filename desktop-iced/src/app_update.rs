fn update(state: &mut Av33, message: Message) -> Task<Message> {
    match message {
        Message::BackendReady(result) => {
            match result {
                Ok(info) => {
                    state.backend_state = info.message;
                    state.backend_pid = info.pid;
                    state.backend_url = info.url;
                    state.backend_ready = true;
                }
                Err(err) => {
                    state.backend_state = err;
                    state.backend_ready = false;
                }
            }
            if state.session_loaded && state.join.is_none() && !state.invite_key.trim().is_empty() {
                return update(state, Message::Unlock);
            }
            Task::batch(vec![
                Task::perform(api_status(state.backend_url.clone()), Message::StatusLoaded),
                ping_task(state),
            ])
        }
        Message::SessionLoaded(saved) => {
            state.session_loaded = true;
            if let Some(saved) = saved {
                if state.invite_key.trim().is_empty() {
                    state.invite_key = saved.key.clone();
                }
                if !saved.selected_server_id.is_empty() {
                    state.selected_server_id =
                        normalize_server_id(&resolve_saved_server_id(&saved.selected_server_id));
                }
                state.joins = saved
                    .joins
                    .into_iter()
                    .map(|mut stored| {
                        stored.server_id =
                            normalize_server_id(&resolve_saved_server_id(&stored.server_id));
                        stored.join.client_server_id =
                            normalize_server_id(&stored.join.client_server_id);
                        stored.selected_protocol_id =
                            resolve_saved_protocol_id(&stored.join, stored.selected_protocol_id);
                        stored
                    })
                    .collect();
                if state.joins.is_empty() {
                    if let Some(mut join) = saved.join {
                        let server_id = normalize_server_id(&resolve_saved_server_id(
                            &saved.selected_server_id,
                        ));
                        join.client_server_id = server_id.clone();
                        let selected_protocol_id =
                            resolve_saved_protocol_id(&join, saved.selected_protocol_id.clone());
                        state.joins.push(SavedJoin {
                            server_id,
                            join,
                            selected_protocol_id,
                        });
                    }
                }
                state.selected_protocol_id = saved.selected_protocol_id;
                state.split_mode = match saved.split_mode.as_str() {
                    "include" => SplitMode::Include,
                    "exclude" => SplitMode::Exclude,
                    _ => SplitMode::All,
                };
                state.split_processes = saved.split_processes.join("\n");
                state.split_paths = saved.split_paths.join("\n");
                state.join = state.join_for_selected();
                if let Some(join) = state.join.clone() {
                    state.selected_protocol_id =
                        resolve_saved_protocol_id(&join, state.selected_protocol_id.take());
                }
                if state.selected_protocol_id.is_none() {
                    state.selected_protocol_id = state
                        .stored_join_for_selected()
                        .and_then(|stored| stored.selected_protocol_id.clone())
                        .or_else(|| {
                            state
                                .join
                                .as_ref()
                                .and_then(|join| join.profiles.iter().map(profile_id_of).next())
                        });
                }
                merge_servers(state);
                if state.join.is_some() {
                    state.log_text = "Saved key restored. Profiles loaded.".to_string();
                    return ping_task(state);
                }
                if state.backend_ready && !state.invite_key.trim().is_empty() {
                    return update(state, Message::Unlock);
                }
            }
            Task::none()
        }
        Message::InviteChanged(value) => {
            if state.invite_key != value {
                state.join = None;
                state.joins.clear();
                state.selected_protocol_id = None;
                state.server_join_busy = false;
                state.server_join_pending = 0;
                let _ = fs::remove_file(session_path());
            }
            state.invite_key = value;
            if is_complete_invite_key(&state.invite_key) {
                let key = state.invite_key.trim().to_string();
                Task::perform(
                    async move {
                        tokio::time::sleep(Duration::from_millis(350)).await;
                        key
                    },
                    Message::PersistInvite,
                )
            } else {
                Task::none()
            }
        }
        Message::PersistInvite(key) => {
            if state.invite_key.trim() != key {
                return Task::none();
            }
            Task::perform(
                async move {
                    let _ = tokio::task::spawn_blocking(move || schedule_portable_key_update(&key))
                        .await;
                },
                |_| Message::Noop,
            )
        }
        Message::PasteShortcut => {
            if state.join.is_none() {
                iced::clipboard::read().map(Message::PasteInvite)
            } else {
                Task::none()
            }
        }
        Message::PasteInvite(value) => {
            if let Some(value) = value {
                state.invite_key = value
                    .chars()
                    .filter(|character| !character.is_control())
                    .collect::<String>()
                    .trim()
                    .to_string();
            }
            let mut tasks = vec![
                text_input::focus(INVITE_INPUT_ID),
                text_input::move_cursor_to_end(INVITE_INPUT_ID),
            ];
            if is_complete_invite_key(&state.invite_key) {
                let key = state.invite_key.trim().to_string();
                tasks.push(Task::perform(async move { key }, Message::PersistInvite));
            }
            Task::batch(tasks)
        }
        Message::FocusInvite => {
            if state.join.is_none() {
                text_input::focus(INVITE_INPUT_ID)
            } else {
                Task::none()
            }
        }
        Message::CopyInvite => iced::clipboard::write(state.invite_key.trim().to_string()),
        Message::Unlock => {
            let Some(server) = state.selected_server().cloned() else {
                state.log_text = "No server selected.".to_string();
                return Task::none();
            };
            if state.invite_key.trim().is_empty() {
                state.log_text = "Paste an invite key first.".to_string();
                return Task::none();
            }
            if let Err(err) = schedule_portable_key_update(state.invite_key.trim()) {
                state.log_text = format!("Could not store key inside portable EXE: {err}");
            }
            state.busy = true;
            state.log_text = format!("Checking key on {}...", server.name);
            Task::perform(
                api_join(
                    state.backend_url.clone(),
                    server,
                    state.invite_key.trim().to_string(),
                    state.device_id.clone(),
                ),
                Message::UnlockFinished,
            )
        }
        Message::UnlockFinished(result) => {
            state.busy = false;
            match result {
                Ok(mut join) => {
                    state.diagnostics = None;
                    join.client_server_id = state.selected_server_id.clone();
                    if let Some(server) = state.selected_server() {
                        join.client_server_host = server.host.clone();
                    }
                    let remembered = state.selected_protocol_id.clone().or_else(|| {
                        state
                            .stored_join_for_selected()
                            .and_then(|stored| stored.selected_protocol_id.clone())
                    });
                    let remembered_enabled = remembered.as_ref().is_some_and(|id| {
                        join.profiles.iter().any(|profile| {
                            profile_id_of(profile) == *id
                                && profile
                                    .get("enabled")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(true)
                        })
                    });
                    state.selected_protocol_id = if remembered_enabled {
                        remembered
                    } else {
                        join.profiles
                            .iter()
                            .find(|profile| {
                                profile
                                    .get("enabled")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(true)
                            })
                            .map(profile_id_of)
                    };
                    state.join = Some(join.clone());
                    let selected_server_id = state.selected_server_id.clone();
                    state.store_join_for_server(&selected_server_id, &join);
                    merge_servers(state);
                    let _ = save_session(SavedSession {
                        key: state.invite_key.trim().to_string(),
                        join: None,
                        joins: state.joins.clone(),
                        selected_server_id: state.selected_server_id.clone(),
                        selected_protocol_id: state.selected_protocol_id.clone(),
                        split_mode: state.split_mode.as_str().to_string(),
                        split_processes: split_lines(&state.split_processes),
                        split_paths: split_lines(&state.split_paths),
                    });
                    state.log_text = "Key accepted. Profiles loaded.".to_string();
                    let mut tasks = vec![ping_task(state)];
                    state.server_join_pending = 0;
                    for server in state
                        .servers
                        .iter()
                        .filter(|server| server.id != selected_server_id)
                        .cloned()
                    {
                        state.server_join_pending += 1;
                        tasks.push(join_task_for_server(state, server));
                    }
                    state.server_join_busy = state.server_join_pending > 0;
                    Task::batch(tasks)
                }
                Err(err) => {
                    state.log_text = err.to_string();
                    if err.message.contains("HTTP 403") {
                        let _ = schedule_portable_key_update("");
                        state.clear_saved_access();
                        state.log_text =
                            "Invite rejected by server. Saved key was cleared.".to_string();
                        return text_input::focus(INVITE_INPUT_ID);
                    }
                    Task::none()
                }
            }
        }
        Message::ProtocolPicked(name) => {
            state.selected_protocol_id = state.selected_protocol_from_name(&name);
            state.update_stored_protocol_for_selected();
            if state.join.is_some() {
                let _ = save_session(SavedSession {
                    key: state.invite_key.trim().to_string(),
                    join: None,
                    joins: state.joins.clone(),
                    selected_server_id: state.selected_server_id.clone(),
                    selected_protocol_id: state.selected_protocol_id.clone(),
                    split_mode: state.split_mode.as_str().to_string(),
                    split_processes: split_lines(&state.split_processes),
                    split_paths: split_lines(&state.split_paths),
                });
            }
            Task::none()
        }
        Message::ServerPicked(id) => {
            if state.selected_server_id != id {
                if state.status.running {
                    state.log_text = "Disconnect before switching server.".to_string();
                    return Task::none();
                }
                state.selected_server_id = id;
                state.diagnostics = None;
                state.status = ClientStatus::default();
                let selected_join = state.join_for_selected();
                if let Some(join) = selected_join {
                    state.join = Some(join.clone());
                    state.selected_protocol_id = state
                        .stored_join_for_selected()
                        .and_then(|stored| stored.selected_protocol_id.clone())
                        .or_else(|| join.profiles.iter().map(profile_id_of).next());
                    state.server_join_busy = false;
                    state.server_join_pending = 0;
                } else if !state.invite_key.trim().is_empty() {
                    let Some(server) = state.selected_server().cloned() else {
                        return Task::none();
                    };
                    state.server_join_pending = 1;
                    state.server_join_busy = true;
                    state.log_text = format!("Loading {} profiles...", server.name);
                    let _ = save_session(SavedSession {
                        key: state.invite_key.trim().to_string(),
                        join: None,
                        joins: state.joins.clone(),
                        selected_server_id: state.selected_server_id.clone(),
                        selected_protocol_id: state.selected_protocol_id.clone(),
                        split_mode: state.split_mode.as_str().to_string(),
                        split_processes: split_lines(&state.split_processes),
                        split_paths: split_lines(&state.split_paths),
                    });
                    return join_task_for_server(state, server);
                }
                let _ = save_session(SavedSession {
                    key: state.invite_key.trim().to_string(),
                    join: None,
                    joins: state.joins.clone(),
                    selected_server_id: state.selected_server_id.clone(),
                    selected_protocol_id: state.selected_protocol_id.clone(),
                    split_mode: state.split_mode.as_str().to_string(),
                    split_processes: split_lines(&state.split_processes),
                    split_paths: split_lines(&state.split_paths),
                });
                return ping_task(state);
            }
            Task::none()
        }
        Message::RefreshMetrics => ping_task(state),
        Message::Connect => {
            if state.status.running {
                return Task::none();
            }
            let Some(profile) = state.selected_profile() else {
                state.log_text = "Unlock a key and select a protocol first.".to_string();
                return Task::none();
            };
            if profile_uses_legacy_vless_port(&profile) {
                state.log_text = "Refreshing VLESS profile before connecting...".to_string();
                return update(state, Message::Unlock);
            }
            let agent_url = state
                .selected_server()
                .map(|server| server.agent_url.clone())
                .unwrap_or_default();
            let device_id = state
                .join
                .as_ref()
                .map(|join| join.device.id.clone())
                .unwrap_or_default();
            let access_token = state
                .join
                .as_ref()
                .map(|join| join.device.access_token.clone())
                .unwrap_or_default();
            state.busy = true;
            state.cancel_connect = false;
            state.log_text = format!("Starting VPN: {}...", profile_name_of(&profile));
            let bypass_hosts = state
                .servers
                .iter()
                .map(|server| server.host.clone())
                .collect();
            Task::perform(
                api_connect(
                    state.backend_url.clone(),
                    agent_url,
                    profile,
                    device_id,
                    access_token,
                    state.split_payload(),
                    bypass_hosts,
                ),
                Message::Connected,
            )
        }
        Message::Connected(result) => {
            if state.cancel_connect {
                state.busy = false;
                state.cancel_connect = false;
                state.log_text = "Connection attempt canceled.".to_string();
                return Task::perform(api_stop(state.backend_url.clone()), Message::Stopped);
            }
            state.busy = false;
            match result {
                Ok(status) => {
                    state.status = status;
                    state.log_text = if let Some(note) = state
                        .status
                        .probe
                        .as_ref()
                        .and_then(|probe| probe.effective_note.as_ref())
                        .filter(|note| !note.trim().is_empty())
                    {
                        note.clone()
                    } else if state.status.running {
                        "Connected. System VPN mode is active.".to_string()
                    } else {
                        "VPN process did not stay running.".to_string()
                    };
                }
                Err(err) => state.log_text = err.to_string(),
            }
            Task::batch(vec![
                Task::perform(api_status(state.backend_url.clone()), Message::StatusLoaded),
                Task::perform(api_logs(state.backend_url.clone()), Message::LogsLoaded),
                ping_task(state),
            ])
        }
        Message::ServerJoinFinished(server_id, result) => {
            state.server_join_pending = state.server_join_pending.saturating_sub(1);
            state.server_join_busy = state.server_join_pending > 0;
            match result {
                Ok(mut join) => {
                    join.client_server_id = server_id.clone();
                    if let Some(server) = state.servers.iter().find(|server| server.id == server_id)
                    {
                        join.client_server_host = server.host.clone();
                    }
                    state.store_join_for_server(&server_id, &join);
                    let _ = state.save_current_session();
                    if state.selected_server_id == server_id {
                        let remembered = state.selected_protocol_id.clone();
                        state.join = Some(join.clone());
                        state.selected_protocol_id = remembered
                            .filter(|id| {
                                join.profiles
                                    .iter()
                                    .any(|profile| profile_id_of(profile) == *id)
                            })
                            .or_else(|| join.profiles.iter().map(profile_id_of).next());
                    }
                    state.log_text = format!("{} profiles loaded.", server_id);
                }
                Err(err) => {
                    if state.selected_server_id == server_id {
                        state.log_text = format!("Could not load {}: {err}", server_id);
                    }
                }
            }
            Task::none()
        }
        Message::Stop => {
            state.cancel_connect = state.busy;
            state.busy = true;
            state.log_text = "Disconnecting...".to_string();
            Task::perform(api_stop(state.backend_url.clone()), Message::Stopped)
        }
        Message::Stopped(result) => {
            state.busy = false;
            match result {
                Ok(status) => {
                    state.status = status;
                    state.log_text = "Disconnected.".to_string();
                }
                Err(err) => state.log_text = err.to_string(),
            }
            Task::perform(api_logs(state.backend_url.clone()), Message::LogsLoaded)
        }
        Message::StatusLoaded(result) => {
            if let Ok(status) = result {
                state.status = status;
            }
            Task::none()
        }
        Message::LogsLoaded(result) => {
            if let Ok(logs) = result {
                let paths = [logs.event_log, logs.log_path]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("\n");
                let lines = logs.lines.join("\n");
                state.log_text = [paths, lines]
                    .into_iter()
                    .filter(|part| !part.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n");
            }
            Task::none()
        }
        Message::Diagnostics => {
            if state.diagnostics_busy {
                return Task::none();
            }
            state.diagnostics_busy = true;
            state.log_text = "Running proxy, system, DNS and IP diagnostics...".to_string();
            Task::perform(
                api_diagnostics(state.backend_url.clone()),
                Message::DiagnosticsFinished,
            )
        }
        Message::DiagnosticsFinished(result) => {
            state.diagnostics_busy = false;
            match result {
                Ok(report) => {
                    state.diagnostics = Some(report.clone());
                    state.log_text = diagnostics_summary(&report);
                }
                Err(err) => state.log_text = format!("Diagnostics failed: {err}"),
            }
            Task::none()
        }
        Message::SplitModePicked(mode) => {
            state.split_mode = mode;
            if mode != SplitMode::All && !split_supported_on_current_platform() {
                state.log_text = format!(
                    "Application split tunneling is unavailable on {}. The mode will be rejected before start.",
                    platform_name()
                );
            }
            let _ = state.save_current_session();
            if mode != SplitMode::All && cfg!(windows) {
                return update(state, Message::OpenAppPicker);
            }
            Task::none()
        }
        Message::OpenAppPicker => {
            state.app_picker_open = true;
            if !state.desktop_apps.is_empty() || state.apps_loading {
                return Task::none();
            }
            state.apps_loading = true;
            Task::perform(discover_desktop_apps(), Message::AppsLoaded)
        }
        Message::CloseAppPicker => {
            state.app_picker_open = false;
            Task::none()
        }
        Message::AppSearchChanged(value) => {
            state.app_search = value;
            Task::none()
        }
        Message::AppsLoaded(result) => {
            state.apps_loading = false;
            match result {
                Ok(apps) => state.desktop_apps = apps,
                Err(err) => state.log_text = format!("Could not load installed apps: {err}"),
            }
            Task::none()
        }
        Message::AppToggled(path) => {
            let mut paths = split_lines(&state.split_paths);
            if let Some(index) = paths
                .iter()
                .position(|saved| saved.eq_ignore_ascii_case(&path))
            {
                paths.remove(index);
            } else {
                paths.push(path);
            }
            state.split_paths = paths.join("\n");
            let _ = state.save_current_session();
            Task::none()
        }
        Message::CopySelectedProfile => {
            if let Some(profile) = state.selected_profile() {
                if let Some(uri) = profile_uri_of(&profile) {
                    return iced::clipboard::write(uri);
                }
            }
            state.log_text = "Select a protocol with a shareable profile URL first.".to_string();
            Task::none()
        }
        Message::BackupSession => {
            let timestamp = time_stamp_for_filename();
            let path = state_dir().join(format!("session-backup-{timestamp}.json"));
            let result = fs::create_dir_all(state_dir())
                .and_then(|_| {
                    serde_json::to_vec_pretty(&SavedSession {
                        key: state.invite_key.trim().to_string(),
                        join: None,
                        joins: state.joins.clone(),
                        selected_server_id: state.selected_server_id.clone(),
                        selected_protocol_id: state.selected_protocol_id.clone(),
                        split_mode: state.split_mode.as_str().to_string(),
                        split_processes: split_lines(&state.split_processes),
                        split_paths: split_lines(&state.split_paths),
                    })
                    .map_err(std::io::Error::other)
                })
                .and_then(|data| fs::write(&path, data));
            match result {
                Ok(()) => {
                    state.log_text = format!("Portable state backup created: {}", path.display());
                    return iced::clipboard::write(path.display().to_string());
                }
                Err(err) => state.log_text = format!("Could not create backup: {err}"),
            }
            Task::none()
        }
        Message::RefreshLogs => {
            Task::perform(api_logs(state.backend_url.clone()), Message::LogsLoaded)
        }
        Message::CopyLogs => iced::clipboard::write(state.log_text.clone()),
        Message::ThemePicked(theme) => {
            state.theme_choice = theme;
            state.theme = theme.theme();
            let _ = save_theme(theme);
            Task::none()
        }
        Message::WindowFocused => {
            state.window_active = true;
            if state.join.is_none() {
                Task::batch(vec![text_input::focus(INVITE_INPUT_ID), ping_task(state)])
            } else {
                ping_task(state)
            }
        }
        Message::WindowUnfocused => {
            state.window_active = false;
            Task::none()
        }
        Message::StatusTick => {
            Task::perform(api_status(state.backend_url.clone()), Message::StatusLoaded)
        }
        Message::PingTick => {
            if state.window_active {
                ping_task(state)
            } else {
                Task::none()
            }
        }
        Message::PingFinished(id, result) => {
            if let Some(server) = state.selected_server_mut(&id) {
                match result {
                    Ok(ms) => {
                        server.ping_ms = Some(ms);
                        server.up = Some(true);
                        server.error.clear();
                        server.probe_failures = 0;
                    }
                    Err(err) => {
                        server.probe_failures = server.probe_failures.saturating_add(1);
                        server.error = err;
                        if server.probe_failures >= 2 {
                            server.ping_ms = None;
                            server.up = Some(false);
                        }
                    }
                }
            }
            Task::none()
        }
        Message::ToggleDrawer => {
            state.drawer_open = !state.drawer_open;
            state.map_hover = None;
            state.map_drag = None;
            Task::none()
        }
        Message::CloseDrawer => {
            state.drawer_open = false;
            state.map_hover = None;
            state.map_drag = None;
            Task::none()
        }
        Message::MapPressed(point) => {
            state.map_zoom_target = state.map_zoom;
            state.map_drag = Some(MapDrag {
                start: point,
                pan_x: state.map_pan_x,
                pan_y: state.map_pan_y,
            });
            Task::none()
        }
        Message::MapMoved(point) => {
            if let Some(drag) = state.map_drag {
                state.map_pan_x = drag.pan_x + point.x - drag.start.x;
                state.map_pan_y = drag.pan_y + point.y - drag.start.y;
            }
            Task::none()
        }
        Message::MapReleased => {
            state.map_drag = None;
            Task::none()
        }
        Message::MapScrolled {
            delta,
            cursor,
            viewport,
        } => {
            state.map_hover = None;
            let exponent = match delta {
                mouse::ScrollDelta::Lines { y, .. } => y * 0.16,
                mouse::ScrollDelta::Pixels { y, .. } => y * 0.0025,
            };
            state.map_zoom_target =
                (state.map_zoom_target * exponent.clamp(-0.65, 0.65).exp()).clamp(0.75, 4.25);
            state.map_zoom_anchor = cursor;
            state.map_zoom_viewport = viewport;
            Task::none()
        }
        Message::MapZoomTick => {
            let difference = state.map_zoom_target - state.map_zoom;
            let next_zoom = if difference.abs() <= 0.001 {
                state.map_zoom_target
            } else {
                state.map_zoom + difference * 0.34
            };
            let (zoom, pan_x, pan_y) = zoom_toward_cursor_to(
                state.map_zoom,
                next_zoom,
                state.map_pan_x,
                state.map_pan_y,
                state.map_zoom_anchor,
                state.map_zoom_viewport,
            );
            state.map_zoom = zoom;
            state.map_pan_x = pan_x;
            state.map_pan_y = pan_y;
            Task::none()
        }
        Message::MapStressTick => {
            state.map_zoom += 0.035;
            if state.map_zoom > 4.25 {
                state.map_zoom = 0.75;
            }
            state.map_zoom_target = state.map_zoom;
            state.map_hover = None;
            Task::none()
        }
        Message::MapHover(id) => {
            if state.map_hover == id {
                return Task::none();
            }
            state.map_hover = id;
            Task::none()
        }
        Message::Noop => Task::none(),
    }
}
