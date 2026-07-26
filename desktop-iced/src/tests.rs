#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn empty_invite_accepts_first_clipboard_value() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            let _ = update(
                &mut state,
                Message::PasteInvite(Some("\r\nAV33-TEST-TEST-TEST-TEST-TEST-TEST\n".to_string())),
            );
            assert_eq!(state.invite_key, "AV33-TEST-TEST-TEST-TEST-TEST-TEST");
        });
    }

    #[test]
    fn technical_probe_errors_are_hidden_from_user_status() {
        assert_eq!(
            human_server_error("error sending request for url (http://127.0.0.1:4937/api/server/metrics?host=87.58.213.64&agent_url=http%3A%2F%2F87.58.213.64%3A4833)"),
            "Checking server status"
        );
        assert_eq!(
            human_server_error(
                "context deadline exceeded (Client.Timeout exceeded while awaiting headers)"
            ),
            "Agent unavailable"
        );
    }

    #[test]
    fn background_ping_result_updates_unselected_server() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.selected_server_id = "av33-primary".to_string();
            let _ = update(
                &mut state,
                Message::PingFinished("av33-helsinki".to_string(), Ok(42)),
            );

            let helsinki = state
                .servers
                .iter()
                .find(|server| server.id == "av33-helsinki")
                .expect("default Helsinki server");
            assert_eq!(helsinki.ping_ms, Some(42));
            assert_eq!(helsinki.up, Some(true));
        });
    }

    #[test]
    fn server_requires_two_consecutive_probe_failures_before_marking_down() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.servers[0].up = Some(true);
            state.servers[0].ping_ms = Some(50);
            let id = state.servers[0].id.clone();
            let _ = update(
                &mut state,
                Message::PingFinished(id.clone(), Err("timeout".into())),
            );
            assert_eq!(state.servers[0].up, Some(true));
            assert_eq!(state.servers[0].ping_ms, Some(50));
            let _ = update(&mut state, Message::PingFinished(id, Err("timeout".into())));
            assert_eq!(state.servers[0].up, Some(false));
            assert_eq!(state.servers[0].ping_ms, None);
        });
    }

    #[test]
    fn selecting_server_preserves_all_ping_results() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.servers[0].ping_ms = Some(38);
            state.servers[1].ping_ms = Some(29);

            let _ = update(
                &mut state,
                Message::ServerPicked("av33-helsinki".to_string()),
            );

            assert_eq!(state.servers[0].ping_ms, Some(38));
            assert_eq!(state.servers[1].ping_ms, Some(29));
        });
    }

    #[test]
    fn legacy_vless_443_profile_is_detected_before_connect() {
        let profile = json!({
            "id": "vless-reality",
            "uri": "vless://uuid@example.com:443?security=reality&type=tcp"
        });
        assert!(profile_uses_legacy_vless_port(&profile));

        let current = json!({
            "id": "vless-reality",
            "uri": "vless://uuid@example.com:2053?security=reality&type=tcp"
        });
        assert!(!profile_uses_legacy_vless_port(&current));
    }

    #[test]
    fn point_in_country_uses_actual_path_not_only_bounds() {
        let (path, rings) =
            parse_svg_path("M 0 0 L 10 0 L 0 10 Z").expect("triangle path should parse");
        let country = CountryPath {
            name: "Triangle".to_string(),
            bounds: path.bounds(),
            path,
            rings,
        };

        assert!(rect_contains(country.bounds, 8.0, 8.0));
        assert!(!point_in_country(&country, 8.0, 8.0));
        assert!(point_in_country(&country, 2.0, 2.0));
    }

    #[test]
    fn country_aliases_are_kept_as_text_only() {
        assert_eq!(country_display_name("Canada"), "Canada (51-й штат США)");
        assert_eq!(country_display_name("Taiwan"), "Taiwan (China)");
    }

    #[test]
    fn nautical_svg_assets_parse_into_canvas_paths() {
        let glyphs = load_nautical_glyphs();
        assert_eq!(glyphs.len(), NAUTICAL_SVGS.len());
        assert!(glyphs.iter().all(|glyph| !glyph.paths.is_empty()));
        assert!(NAUTICAL_PLACEMENTS
            .iter()
            .all(|placement| placement.glyph < glyphs.len()));
        let waves = ocean_wave_placements();
        assert!(
            waves.len() >= 250 && waves.iter().all(|placement| placement.glyph == 6),
            "the sea chart should have a uniform wave field"
        );
        assert!(
            [0, 7, 8, 9].into_iter().all(|glyph| {
                NAUTICAL_PLACEMENTS[..NAUTICAL_FEATURE_COUNT]
                    .iter()
                    .any(|placement| placement.glyph == glyph)
            }),
            "every ship silhouette should appear on the chart"
        );
        assert!(glyphs
            .iter()
            .flat_map(|glyph| glyph.paths.iter())
            .all(|path| { path.path.bounds().width() > 0.0 || path.path.bounds().height() > 0.0 }));
        assert!(
            glyphs[8].paths.len() >= 30,
            "the drakkar must remain a detailed engraved vector"
        );
        assert!(
            glyphs[7].paths.len() >= 30 && glyphs[9].paths.len() >= 30,
            "the knarr and merchant cog must remain detailed engraved vectors"
        );
        let countries = extract_country_paths(INDEX_HTML);
        let land_overlaps = NAUTICAL_PLACEMENTS[..NAUTICAL_FEATURE_COUNT]
            .iter()
            .enumerate()
            .filter_map(|(index, placement)| {
                (!nautical_placement_is_open_water(placement, &countries)).then_some(index)
            })
            .collect::<Vec<_>>();
        assert!(
            land_overlaps.is_empty(),
            "large nautical ornaments must stay completely in open water: {land_overlaps:?}"
        );
    }

    #[test]
    fn wrapped_map_covers_viewport_after_large_horizontal_pan() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.map_pan_x = 12_345.0;
            let map = VectorMap::from_state(&state);
            let bounds = Rectangle::with_size(Size::new(1160.0, 760.0));
            let rects = map.wrapped_map_rects(bounds);
            assert!(rects.iter().any(|rect| rect.x <= 0.0));
            assert!(rects.iter().any(|rect| rect.x + rect.width >= bounds.width));
            assert!(
                rects.len() <= 3,
                "only wrapped copies intersecting the viewport should be drawn"
            );
        });
    }

    #[test]
    fn saved_server_and_protocol_choices_are_sha256_hashed() {
        let session = SavedSession {
            key: String::new(),
            join: None,
            joins: vec![SavedJoin {
                server_id: "av33-primary".to_string(),
                join: test_join("av33-primary", 0),
                selected_protocol_id: Some("hysteria2".to_string()),
            }],
            selected_server_id: "av33-primary".to_string(),
            selected_protocol_id: Some("hysteria2".to_string()),
            split_mode: "all".to_string(),
            split_processes: Vec::new(),
            split_paths: Vec::new(),
        };
        let value = serde_json::to_value(session).expect("session should serialize");
        assert_eq!(value["selected_server_id"], choice_hash("av33-primary"));
        assert_eq!(value["selected_protocol_id"], choice_hash("hysteria2"));
        assert_eq!(value["joins"][0]["server_id"], choice_hash("av33-primary"));
    }

    #[test]
    fn server_joins_are_stored_per_real_server_profile() {
        let mut state = Av33::new();
        state.selected_protocol_id = Some("hysteria2".to_string());
        let join = test_join("av33-primary", 0);
        state.store_join_for_server("av33-primary", &join);
        state.store_join_for_server("av33-helsinki", &join);
        assert_eq!(state.joins.len(), state.servers.len());
        assert!(state
            .joins
            .iter()
            .any(|join| join.server_id == "av33-primary"));
        assert!(state
            .joins
            .iter()
            .any(|join| join.server_id == "av33-helsinki"));
    }

    #[test]
    fn ctrl_v_is_recognized_before_the_input_contains_text() {
        let key = keyboard::Key::Character("v".into());
        let physical = keyboard::key::Physical::Code(keyboard::key::Code::KeyV);
        assert!(is_paste_key(&key, physical, keyboard::Modifiers::COMMAND));
        assert!(!is_paste_key(&key, physical, keyboard::Modifiers::empty()));
    }

    #[test]
    fn ctrl_russian_m_uses_the_physical_v_key_for_paste() {
        let key = keyboard::Key::Character("м".into());
        let physical = keyboard::key::Physical::Code(keyboard::key::Code::KeyV);
        assert!(is_paste_key(&key, physical, keyboard::Modifiers::COMMAND));
    }

    #[test]
    fn portable_key_footer_round_trips_and_replaces_without_sidecar_state() {
        let mut executable = b"MZ-fake-portable-executable".to_vec();
        replace_embedded_key(&mut executable, "AV33-FIRST").expect("store first key");
        assert_eq!(
            embedded_key_from_bytes(&executable).as_deref(),
            Some("AV33-FIRST")
        );
        replace_embedded_key(&mut executable, "AV33-SECOND").expect("replace key");
        assert_eq!(
            embedded_key_from_bytes(&executable).as_deref(),
            Some("AV33-SECOND")
        );
        replace_embedded_key(&mut executable, "").expect("clear key");
        assert_eq!(executable, b"MZ-fake-portable-executable");
    }

    #[test]
    fn complete_invite_is_detected_for_automatic_exe_persistence() {
        assert!(is_complete_invite_key("AV33-TEST-TEST-TEST-TEST-TEST-TEST"));
        assert!(!is_complete_invite_key("AV33-TEST-TEST"));
    }

    #[test]
    fn zoom_keeps_the_same_map_point_under_the_cursor() {
        let viewport = Size::new(886.0, 760.0);
        let cursor = Point::new(233.0, 318.0);
        let before = map_rect_for(Rectangle::with_size(viewport), 1.0, 0.0, 0.0);
        let map_x = (cursor.x - before.x) / before.width;
        let map_y = (cursor.y - before.y) / before.height;
        let (zoom, pan_x, pan_y) = zoom_toward_cursor(1.0, 0.0, 0.0, 0.5, cursor, viewport);
        let after = map_rect_for(Rectangle::with_size(viewport), zoom, pan_x, pan_y);
        let projected = Point::new(
            after.x + map_x * after.width,
            after.y + map_y * after.height,
        );
        assert!((projected.x - cursor.x).abs() < 0.001);
        assert!((projected.y - cursor.y).abs() < 0.001);
    }

    #[test]
    fn zoom_animation_converges_without_moving_its_map_anchor() {
        let viewport = Size::new(886.0, 760.0);
        let cursor = Point::new(640.0, 280.0);
        let before = map_rect_for(Rectangle::with_size(viewport), 1.0, 0.0, 0.0);
        let map_x = (cursor.x - before.x) / before.width;
        let map_y = (cursor.y - before.y) / before.height;
        let (zoom, pan_x, pan_y) = zoom_toward_cursor_to(1.0, 1.34, 0.0, 0.0, cursor, viewport);
        let after = map_rect_for(Rectangle::with_size(viewport), zoom, pan_x, pan_y);
        assert!((after.x + map_x * after.width - cursor.x).abs() < 0.001);
        assert!((after.y + map_y * after.height - cursor.y).abs() < 0.001);
    }

    #[test]
    fn opening_drawer_clears_map_hover_and_marks_overlay_region() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.map_hover = Some("United Kingdom".to_string());
            let _ = update(&mut state, Message::ToggleDrawer);
            assert!(state.drawer_open);
            assert!(state.map_hover.is_none());
            assert!(VectorMap::from_state(&state).drawer_open);

            let _ = update(&mut state, Message::CloseDrawer);
            assert!(!state.drawer_open);
            assert!(!VectorMap::from_state(&state).drawer_open);
        });
    }

    #[test]
    fn extracted_countries_have_hit_test_rings_and_skip_antarctica() {
        let countries = extract_country_paths(INDEX_HTML);
        assert!(
            countries.iter().all(|country| country.name != "Antarctica"),
            "Antarctica should stay hidden from the desktop map"
        );
        assert!(
            countries.iter().any(|country| !country.rings.is_empty()),
            "country hover needs polygon rings for accurate hit testing"
        );
    }

    #[test]
    fn protocol_choice_is_remembered_per_server() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.invite_key = "AV33-TEST-TEST-TEST-TEST-TEST-TEST".to_string();
            state.joins = vec![
                SavedJoin {
                    server_id: "av33-primary".to_string(),
                    join: test_join("av33-primary", 100),
                    selected_protocol_id: Some("vless-reality".to_string()),
                },
                SavedJoin {
                    server_id: "av33-helsinki".to_string(),
                    join: test_join("av33-helsinki", 100),
                    selected_protocol_id: Some("hysteria2".to_string()),
                },
            ];
            state.selected_server_id = "av33-primary".to_string();
            state.join = state.join_for_selected();
            state.selected_protocol_id = Some("vless-reality".to_string());

            let _ = update(
                &mut state,
                Message::ProtocolPicked("Shadowsocks 2022".to_string()),
            );
            assert_eq!(
                state
                    .stored_join_for_selected()
                    .and_then(|stored| stored.selected_protocol_id.as_deref()),
                Some("shadowsocks-2022")
            );

            let _ = update(
                &mut state,
                Message::ServerPicked("av33-helsinki".to_string()),
            );
            assert_eq!(state.selected_protocol_id.as_deref(), Some("hysteria2"));

            let _ = update(
                &mut state,
                Message::ServerPicked("av33-primary".to_string()),
            );
            assert_eq!(
                state.selected_protocol_id.as_deref(),
                Some("shadowsocks-2022")
            );
        });
    }

    #[test]
    fn speed_limit_label_comes_from_current_invite() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.join = Some(test_join("av33-primary", 100));
            assert_eq!(state.speed_limit(), "100 Mbps");

            state.join = Some(test_join("av33-primary", 0));
            assert_eq!(state.speed_limit(), "Unlimited");
        });
    }

    #[test]
    fn app_picker_selection_drives_split_tunnel_paths() {
        let mut state = Av33::new();
        state.split_mode = SplitMode::Include;
        let path = r"C:\Program Files\AV33 Test\av33-split-probe.exe".to_string();
        let _ = update(&mut state, Message::AppToggled(path.clone()));
        assert_eq!(split_lines(&state.split_paths), vec![path.clone()]);
        assert_eq!(state.split_payload()["process_paths"][0], path);
        let _ = update(&mut state, Message::AppToggled(path));
        assert!(split_lines(&state.split_paths).is_empty());
    }

    #[test]
    fn cached_access_restores_profiles_without_live_unlock() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            let cached = test_join("av33-amsterdam", 0);
            let _ = update(
                &mut state,
                Message::SessionLoaded(Some(SavedSession {
                    key: "AV33-TEST-TEST-TEST-TEST-TEST-TEST".to_string(),
                    join: Some(cached.clone()),
                    joins: vec![SavedJoin {
                        server_id: "av33-amsterdam".to_string(),
                        join: cached,
                        selected_protocol_id: Some("hysteria2".to_string()),
                    }],
                    selected_server_id: "av33-amsterdam".to_string(),
                    selected_protocol_id: Some("hysteria2".to_string()),
                    split_mode: "all".to_string(),
                    split_processes: Vec::new(),
                    split_paths: Vec::new(),
                })),
            );

            assert_eq!(state.selected_server_id, "av33-helsinki");
            assert!(state.join.is_some());
            assert_eq!(state.joins.len(), 1);
            assert_eq!(state.selected_protocol_id.as_deref(), Some("hysteria2"));
            assert_eq!(state.log_text, "Saved key restored. Profiles loaded.");
        });
    }

    #[test]
    fn portable_state_footer_stores_session_and_settings_without_sidecar() {
        let session = SavedSession {
            key: "AV33-TEST-TEST-TEST-TEST-TEST-TEST".to_string(),
            join: Some(test_join("av33-primary", 0)),
            joins: Vec::new(),
            selected_server_id: "av33-primary".to_string(),
            selected_protocol_id: Some("vless-reality".to_string()),
            split_mode: "exclude".to_string(),
            split_processes: Vec::new(),
            split_paths: vec![r"C:\Program Files\Browser\browser.exe".to_string()],
        };
        let state = PortableState {
            version: 2,
            key: session.key.clone(),
            session: Some(session),
            theme: "dark".to_string(),
        };
        let mut executable = b"MZ-fake-portable-executable".to_vec();
        replace_embedded_portable_state(&mut executable, &state).expect("store portable state");
        let restored =
            embedded_portable_state_from_bytes(&executable).expect("read portable state");
        assert_eq!(restored.version, 2);
        assert_eq!(restored.key, state.key);
        assert_eq!(restored.theme, "dark");
        assert_eq!(
            restored
                .session
                .as_ref()
                .map(|session| session.split_mode.as_str()),
            Some("exclude")
        );
        assert!(embedded_key_from_bytes(&executable).is_none());
    }

    #[test]
    fn legacy_remote_catalog_cannot_restore_amsterdam() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            let mut joined = test_join("av33-primary", 0);
            joined.servers.push(ServerItem {
                id: "av33-amsterdam".to_string(),
                name: "AV33 Amsterdam".to_string(),
                host: "45.88.14.42".to_string(),
                agent_url: "http://45.88.14.42:4833".to_string(),
                city: "Amsterdam".to_string(),
                country: "Netherlands".to_string(),
                lat: 52.3676,
                lon: 4.9041,
                up: None,
                ping_ms: None,
                error: String::new(),
                probe_failures: 0,
            });
            state.join = Some(joined);
            merge_servers(&mut state);

            assert_eq!(state.servers.len(), 2);
            assert!(state
                .servers
                .iter()
                .any(|server| server.id == "av33-helsinki"));
            assert!(!state
                .servers
                .iter()
                .any(|server| server.id == "av33-amsterdam"));
        });
    }

    #[test]
    fn changing_key_clears_old_profiles() {
        with_temp_localappdata(|| {
            let mut state = Av33::new();
            state.invite_key = "AV33-OLD".to_string();
            state.join = Some(test_join("av33-primary", 0));
            state.joins.push(SavedJoin {
                server_id: "av33-primary".to_string(),
                join: test_join("av33-primary", 0),
                selected_protocol_id: Some("vless-reality".to_string()),
            });

            let _ = update(&mut state, Message::InviteChanged("AV33-NEW".to_string()));

            assert!(state.join.is_none());
            assert!(state.joins.is_empty());
            assert!(state.selected_protocol_id.is_none());
        });
    }

    fn with_temp_localappdata(test: impl FnOnce()) {
        let _guard = ENV_LOCK.lock().expect("env test lock");
        let old = std::env::var_os("LOCALAPPDATA");
        let old_persistent = std::env::var_os("AV33_PERSISTENT_STATE_DIR");
        let old_portable = std::env::var_os("AV33_PORTABLE_DIR");
        let dir = std::env::temp_dir().join(format!(
            "av33-iced-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        std::env::set_var("LOCALAPPDATA", &dir);
        std::env::remove_var("AV33_PERSISTENT_STATE_DIR");
        std::env::remove_var("AV33_PORTABLE_DIR");
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(test));
        if let Some(old) = old {
            std::env::set_var("LOCALAPPDATA", old);
        } else {
            std::env::remove_var("LOCALAPPDATA");
        }
        if let Some(old) = old_persistent {
            std::env::set_var("AV33_PERSISTENT_STATE_DIR", old);
        } else {
            std::env::remove_var("AV33_PERSISTENT_STATE_DIR");
        }
        if let Some(old) = old_portable {
            std::env::set_var("AV33_PORTABLE_DIR", old);
        } else {
            std::env::remove_var("AV33_PORTABLE_DIR");
        }
        let _ = fs::remove_dir_all(dir);
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    }

    fn test_join(server_id: &str, speed_limit_mbps: i64) -> JoinData {
        JoinData {
            device: PublicDevice {
                id: "dev_test".to_string(),
                access_token: "token_test".to_string(),
            },
            invite: PublicInvite {
                speed_limit_mbps: Some(speed_limit_mbps),
                ..PublicInvite::default()
            },
            servers: Vec::new(),
            profiles: vec![
                json!({"id":"vless-reality","name":"VLESS REALITY","enabled":true}),
                json!({"id":"hysteria2","name":"Hysteria2","enabled":true}),
                json!({"id":"shadowsocks-2022","name":"Shadowsocks 2022","enabled":true}),
            ],
            client_server_id: server_id.to_string(),
            client_server_host: "203.0.113.10".to_string(),
        }
    }
}
