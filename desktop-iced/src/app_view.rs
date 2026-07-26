fn view(state: &Av33) -> Element<'_, Message> {
    let mut base = stack![
        map_stage(state),
        container(right_rail(state))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(alignment::Horizontal::Right)
            .align_y(alignment::Vertical::Top),
    ]
    .height(Length::Fill);

    if state.drawer_open {
        base = base.push(
            container(drawer_layer(state))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(alignment::Horizontal::Left)
                .align_y(alignment::Vertical::Top),
        );
    }
    if state.app_picker_open {
        base = base.push(app_picker_layer(state));
    }
    base.into()
}

fn map_stage(state: &Av33) -> Element<'_, Message> {
    let backdrop: Element<'_, Message> = shader::Shader::new(MapBackdrop {
        zoom: state.map_zoom,
        pan_x: state.map_pan_x,
        pan_y: state.map_pan_y,
        light: matches!(state.theme_choice, AppTheme::Light),
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into();
    let map: Element<'_, Message> = Element::new(VectorMap::from_state(state));

    let menu_seal = container(
        button(text("≡").size(25))
            .width(42)
            .height(42)
            .style(atlas_menu_button_style)
            .on_press(Message::ToggleDrawer),
    )
    .padding(2)
    .style(atlas_menu_frame_style);
    let menu = container(menu_seal)
        .padding(18)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(alignment::Horizontal::Left)
        .align_y(alignment::Vertical::Top);

    let brand_label = container(
        column![
            text("AV33").size(30),
            text(state.connection_label().to_uppercase()).size(12),
        ]
        .spacing(2),
    )
    .padding([7, 11])
    .style(map_brand_style);
    let brand = container(brand_label)
        .padding(18)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(alignment::Horizontal::Left)
        .align_y(alignment::Vertical::Bottom);

    let mut layers = stack![backdrop, map, menu, brand];
    if state.join.is_none() {
        layers = layers.push(key_layer(state));
    }

    container(layers)
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true)
        .style(stage_style)
        .into()
}

fn key_layer(state: &Av33) -> Element<'_, Message> {
    let panel = column![
        text("INVITE KEY").size(12),
        row![
            text_input("AV33-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX", &state.invite_key)
                .id(INVITE_INPUT_ID)
                .on_input(Message::InviteChanged)
                .on_paste(Message::InviteChanged)
                .padding(12)
                .size(16),
            guarded_button(
                "Copy",
                !state.invite_key.trim().is_empty(),
                Message::CopyInvite
            )
            .width(Length::Fixed(82.0)),
            guarded_button("Unlock", !state.busy, Message::Unlock).width(Length::Fixed(112.0)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        text("Enter a key to load available VPN locations.").size(12),
    ]
    .spacing(8);

    container(
        container(panel)
            .padding(14)
            .width(Length::Fixed(610.0))
            .style(panel_style),
    )
    .padding(86)
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(alignment::Horizontal::Center)
    .align_y(alignment::Vertical::Top)
    .into()
}

fn drawer_layer(state: &Av33) -> Element<'_, Message> {
    let log_text = last_event_text(&state.log_text);
    let protocol_count = state
        .join
        .as_ref()
        .map(|join| join.profiles.len())
        .unwrap_or(0);
    let selected = state
        .selected_server()
        .map(|server| {
            server
                .ping_ms
                .map(|ping| format!("{} · {ping} ms", server.name))
                .unwrap_or_else(|| server.name.clone())
        })
        .unwrap_or_else(|| "No server".to_string());
    let split_fields: Element<'_, Message> = if state.split_mode == SplitMode::All {
        text("Full tunnel · no application filter").size(10).into()
    } else {
        let selected = split_lines(&state.split_paths);
        let summary = if selected.is_empty() {
            "No applications selected".to_string()
        } else {
            format!(
                "{} application{} selected",
                selected.len(),
                if selected.len() == 1 { "" } else { "s" }
            )
        };
        row![
            text(summary).size(10),
            iced::widget::horizontal_space(),
            button(text("Choose apps").size(11))
                .style(secondary_button_style)
                .on_press(Message::OpenAppPicker),
        ]
        .align_y(Alignment::Center)
        .into()
    };

    let drawer = column![
        row![
            column![text("AV33").size(23), text("CONTROL").size(11),].spacing(0),
            iced::widget::horizontal_space(),
            button(text("x").size(15))
                .style(icon_button_style)
                .on_press(Message::CloseDrawer),
        ]
        .align_y(Alignment::Center),
        row![
            container(
                column![
                    text("PROTOCOL").size(10),
                    pick_list(
                        state.protocol_names(),
                        state.selected_protocol_name(),
                        Message::ProtocolPicked
                    )
                    .style(select_style)
                    .placeholder("No protocols"),
                    text(format!("{protocol_count} available")).size(10),
                ]
                .spacing(3),
            )
            .width(Length::Fill),
            container(
                column![
                    text("THEME").size(10),
                    pick_list(
                        AppTheme::ALL,
                        Some(state.theme_choice),
                        Message::ThemePicked
                    )
                    .style(select_style),
                ]
                .spacing(3),
            )
            .width(Length::Fixed(96.0)),
        ]
        .spacing(8),
        row![
            guarded_button(
                "Copy profile URL",
                state
                    .selected_profile()
                    .and_then(|profile| profile_uri_of(&profile))
                    .is_some(),
                Message::CopySelectedProfile,
            )
            .width(Length::Fill),
            guarded_button("Backup state", true, Message::BackupSession).width(Length::Fill),
        ]
        .spacing(8),
        container(
            column![
                row![
                    text("SPLIT TUNNEL").size(10),
                    iced::widget::horizontal_space(),
                    pick_list(
                        SplitMode::ALL,
                        Some(state.split_mode),
                        Message::SplitModePicked,
                    )
                    .style(select_style),
                ]
                .align_y(Alignment::Center),
                text(format!(
                    "{} · {}",
                    state.split_mode.description(),
                    platform_name()
                ))
                .size(10),
                split_fields,
            ]
            .spacing(4),
        )
        .padding(8)
        .style(subtle_panel_style),
        row![
            info_block(
                "VPN",
                if state.status.running {
                    display_protocol_id(state.status.protocol_id.as_deref().unwrap_or(""))
                } else {
                    "Disconnected".to_string()
                },
            ),
            info_block("ACCESS", state.access_left()),
        ]
        .spacing(8),
        info_block("SELECTED", selected),
        diagnostics_panel(state),
        container(
            row![
                column![
                    text("INVITE KEY").size(10),
                    text(if state.invite_key.trim().is_empty() {
                        "No key".to_string()
                    } else {
                        state.invite_key.clone()
                    })
                    .size(11),
                ]
                .spacing(2),
                iced::widget::horizontal_space(),
                guarded_button(
                    "Copy",
                    !state.invite_key.trim().is_empty(),
                    Message::CopyInvite
                )
                .width(Length::Fixed(66.0)),
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(8)
        .style(subtle_panel_style),
        container(
            column![
                row![
                    text("LAST EVENT").size(11),
                    iced::widget::horizontal_space(),
                    button(text("Refresh").size(12))
                        .style(secondary_button_style)
                        .on_press(Message::RefreshLogs),
                    button(text("Copy").size(12))
                        .style(secondary_button_style)
                        .on_press(Message::CopyLogs),
                ]
                .align_y(Alignment::Center),
                text(if log_text.is_empty() {
                    "No recent events".to_string()
                } else {
                    compact_log_text(&state.log_text)
                })
                .size(10),
            ]
            .spacing(4),
        )
        .height(Length::Fixed(92.0))
        .width(Length::Fill)
        .padding(8)
        .style(subtle_panel_style),
    ]
    .spacing(5)
    .padding(10);

    container(drawer)
        .width(Length::Fixed(330.0))
        .height(Length::Fill)
        .padding(10)
        .style(panel_style)
        .into()
}

fn app_picker_layer(state: &Av33) -> Element<'_, Message> {
    let selected = split_lines(&state.split_paths);
    let query = state.app_search.trim().to_lowercase();
    let filtered = state
        .desktop_apps
        .iter()
        .filter(|app| {
            query.is_empty()
                || app.name.to_lowercase().contains(&query)
                || app.path.to_lowercase().contains(&query)
        })
        .take(200);

    let mut apps = column![].spacing(3);
    for app in filtered {
        let path = app.path.clone();
        let checked = selected
            .iter()
            .any(|saved| saved.eq_ignore_ascii_case(&path));
        apps = apps.push(
            container(
                column![
                    checkbox(app.name.clone(), checked)
                        .on_toggle(move |_| Message::AppToggled(path.clone()))
                        .size(16)
                        .text_size(13),
                    text(app.path.clone()).size(9),
                ]
                .spacing(2),
            )
            .width(Length::Fill)
            .padding([7, 9])
            .style(subtle_panel_style),
        );
    }

    let status = if state.apps_loading {
        "Finding installed applications...".to_string()
    } else if state.desktop_apps.is_empty() {
        "No desktop applications found".to_string()
    } else {
        format!(
            "{} found · {} selected",
            state.desktop_apps.len(),
            selected.len()
        )
    };
    let panel = column![
        row![
            column![
                text("Choose applications").size(19),
                text(state.split_mode.description()).size(11)
            ]
            .spacing(2),
            iced::widget::horizontal_space(),
            button(text("x").size(14))
                .style(icon_button_style)
                .on_press(Message::CloseAppPicker),
        ]
        .align_y(Alignment::Center),
        text_input("Search applications", &state.app_search)
            .on_input(Message::AppSearchChanged)
            .padding(9)
            .size(13),
        text(status).size(10),
        scrollable(apps).height(Length::Fill),
        row![
            text("Changes apply on the next VPN connection.").size(10),
            iced::widget::horizontal_space(),
            button(text("Done").size(12))
                .style(primary_button_style)
                .on_press(Message::CloseAppPicker),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(10);

    container(
        container(panel)
            .width(Length::Fixed(560.0))
            .height(Length::Fixed(600.0))
            .padding(16)
            .style(panel_style),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(alignment::Horizontal::Center)
    .align_y(alignment::Vertical::Center)
    .into()
}

async fn discover_desktop_apps() -> Result<Vec<DesktopApp>, String> {
    #[cfg(windows)]
    {
        let script = r#"
[Console]::OutputEncoding = [Text.UTF8Encoding]::new()
$items = New-Object System.Collections.Generic.List[object]
$shell = New-Object -ComObject WScript.Shell
$roots = @(
  (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'),
  (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs')
)
foreach ($root in $roots) {
  if (-not (Test-Path -LiteralPath $root)) { continue }
  Get-ChildItem -LiteralPath $root -Filter *.lnk -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
    try {
      $shortcut = $shell.CreateShortcut($_.FullName)
      $target = [Environment]::ExpandEnvironmentVariables($shortcut.TargetPath)
      if ($target -and [IO.Path]::GetExtension($target) -ieq '.exe' -and (Test-Path -LiteralPath $target)) {
        $items.Add([pscustomobject]@{ name = $_.BaseName; path = [IO.Path]::GetFullPath($target) })
      }
    } catch {}
  }
}
Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object { $_.ExecutablePath } | ForEach-Object {
  try {
    $name = [IO.Path]::GetFileNameWithoutExtension($_.Name)
    $items.Add([pscustomobject]@{ name = $name; path = [IO.Path]::GetFullPath($_.ExecutablePath) })
  } catch {}
}
$unique = @($items | Sort-Object name,path | Group-Object { $_.path.ToLowerInvariant() } | ForEach-Object { $_.Group[0] })
ConvertTo-Json -InputObject $unique -Compress
"#;
        let mut command = Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .stdout(Stdio::piped());
        command.creation_flags(CREATE_NO_WINDOW);
        let output = command
            .output()
            .map_err(|err| format!("start application discovery: {err}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        let mut apps: Vec<DesktopApp> = serde_json::from_slice(&output.stdout)
            .map_err(|err| format!("read application list: {err}"))?;
        apps.retain(|app| !app.name.trim().is_empty() && !app.path.trim().is_empty());
        apps.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
        apps.dedup_by(|left, right| left.path.eq_ignore_ascii_case(&right.path));
        Ok(apps)
    }
    #[cfg(not(windows))]
    {
        Err("application discovery is currently available on Windows".to_string())
    }
}

fn right_rail(state: &Av33) -> Element<'_, Message> {
    let servers = state.servers.iter().fold(
        column![row![
            text("SERVERS").size(12),
            iced::widget::horizontal_space(),
            button("Refresh")
                .style(secondary_button_style)
                .on_press(Message::RefreshMetrics)
        ]
        .align_y(Alignment::Center)]
        .spacing(12),
        |list, server| list.push(server_button(server, &state.selected_server_id)),
    );

    let actions = container(
        column![
            guarded_button(
                "Connect",
                !state.busy && !state.server_join_busy && !state.status.running,
                Message::Connect
            )
            .width(Length::Fill),
            guarded_button(
                "Disconnect",
                state.busy || state.status.running,
                Message::Stop
            )
            .width(Length::Fill),
        ]
        .spacing(10),
    )
    .padding(12)
    .style(subtle_panel_style);

    let rail = column![
        container(servers).height(Length::Fill),
        actions,
        metrics_panel(state),
    ]
    .spacing(18)
    .padding(16);

    container(rail)
        .width(Length::Fixed(274.0))
        .height(Length::Fill)
        .style(right_rail_style)
        .into()
}

fn metrics_panel(state: &Av33) -> Element<'_, Message> {
    let selected = state.selected_server();
    let probe = state.status.probe.as_ref();
    let content = column![
        row![
            text(
                selected
                    .map(|server| format!("PROBE - {}", server.name))
                    .unwrap_or_else(|| "NO SERVER".to_string())
            )
            .size(12),
            iced::widget::horizontal_space(),
            guarded_button(
                if state.diagnostics_busy {
                    "..."
                } else {
                    "Test"
                },
                !state.diagnostics_busy,
                Message::Diagnostics,
            )
            .width(Length::Fixed(62.0)),
        ]
        .align_y(Alignment::Center),
        text(
            selected
                .and_then(|server| server.ping_ms)
                .map(|ping| format!("{ping} ms"))
                .unwrap_or_else(|| "Checking".to_string())
        )
        .size(30),
        text(
            selected
                .map(server_state_text)
                .unwrap_or_else(|| "Checking".to_string())
        )
        .size(12),
        text(format!("Limit: {}", state.speed_limit())).size(12),
        text(if state.status.running {
            format!(
                "Tunnel: {}",
                display_protocol_id(state.status.protocol_id.as_deref().unwrap_or("unknown"))
            )
        } else {
            "Tunnel: disconnected".to_string()
        })
        .size(11),
        text(format!(
            "Proxy {} · System {} · DNS {}",
            probe
                .map(|value| if value.proxy_ok { "OK" } else { "FAIL" })
                .unwrap_or("-"),
            probe
                .map(|value| if value.system_ok { "OK" } else { "FAIL" })
                .unwrap_or("-"),
            probe
                .map(|value| if value.system_dns_ok { "OK" } else { "FAIL" })
                .unwrap_or("-"),
        ))
        .size(11),
        text(backend_status_text(state)).size(10),
    ]
    .spacing(6);

    container(content)
        .padding(14)
        .width(Length::Fill)
        .style(panel_style)
        .into()
}

fn diagnostics_panel(state: &Av33) -> Element<'_, Message> {
    let status = state
        .diagnostics
        .as_ref()
        .map(diagnostics_summary)
        .unwrap_or_else(|| "Not run yet".to_string());
    container(
        column![
            row![
                text("DIAGNOSTICS").size(11),
                iced::widget::horizontal_space(),
                guarded_button(
                    if state.diagnostics_busy {
                        "Running..."
                    } else {
                        "Run"
                    },
                    !state.diagnostics_busy,
                    Message::Diagnostics,
                )
                .width(Length::Fixed(82.0)),
            ]
            .align_y(Alignment::Center),
            text(status).size(11),
        ]
        .spacing(7),
    )
    .width(Length::Fill)
    .padding(10)
    .style(subtle_panel_style)
    .into()
}

fn last_event_text(log_text: &str) -> String {
    let clean = log_text
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| {
            !line.is_empty()
                && !line.starts_with("C:\\")
                && !line.contains("\\AppData\\Local\\AV33\\logs\\")
        })
        .unwrap_or("No recent events");
    if clean.chars().count() > 210 {
        clean.chars().take(207).collect::<String>() + "..."
    } else {
        clean.to_string()
    }
}

fn compact_log_text(log_text: &str) -> String {
    let mut lines = log_text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .rev()
        .take(5)
        .map(str::to_string)
        .collect::<Vec<_>>();
    lines.reverse();
    let value = lines.join("\n");
    if value.chars().count() > 620 {
        value.chars().take(617).collect::<String>() + "..."
    } else if value.is_empty() {
        "No recent events".to_string()
    } else {
        value
    }
}

fn guarded_button(
    label: &str,
    enabled: bool,
    message: Message,
) -> iced::widget::Button<'_, Message> {
    let widget = button(text(label).size(16)).style(primary_button_style);
    if enabled {
        widget.on_press(message)
    } else {
        widget
    }
}

fn info_block(label: &'static str, value: String) -> Element<'static, Message> {
    container(column![text(label).size(11), text(value).size(14)].spacing(3))
        .padding(8)
        .width(Length::Fill)
        .style(subtle_panel_style)
        .into()
}

fn server_button<'a>(server: &'a ServerItem, selected_id: &'a str) -> Element<'a, Message> {
    let selected = server.id == selected_id;
    let status = match server.up {
        Some(true) => "up",
        Some(false) => "down",
        None => "checking",
    };
    let dot = match server.up {
        Some(true) => "●",
        Some(false) => "●",
        None => "●",
    };
    let dot_color = match server.up {
        Some(true) => Color::from_rgb8(46, 154, 105),
        Some(false) => Color::from_rgb8(191, 65, 72),
        None => Color::from_rgb8(197, 184, 151),
    };
    button(
        row![
            text(dot).size(20).color(dot_color),
            column![
                text(&server.name).size(17),
                text(format!("{}, {} - {}", server.city, server.country, status)).size(13),
                text(match server.ping_ms {
                    Some(ms) => format!("Latency: {ms} ms"),
                    None if !server.error.is_empty() => human_server_error(&server.error),
                    None => "Latency: checking".to_string(),
                })
                .size(11),
            ]
            .spacing(4)
            .align_x(Alignment::Center),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(12)
    .on_press(Message::ServerPicked(server.id.clone()))
    .style(move |theme, _status| {
        let light = matches!(theme, Theme::Light);
        if selected {
            iced::widget::button::Style {
                background: Some(Background::Color(if light {
                    Color::from_rgb8(230, 210, 166)
                } else {
                    Color::from_rgb8(50, 64, 56)
                })),
                text_color: if light {
                    Color::from_rgb8(49, 42, 31)
                } else {
                    Color::from_rgb8(245, 234, 208)
                },
                border: Border {
                    color: Color::from_rgb8(185, 132, 64),
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..Default::default()
            }
        } else {
            iced::widget::button::Style {
                background: Some(Background::Color(if light {
                    Color::from_rgb8(242, 230, 197)
                } else {
                    Color::from_rgb8(31, 43, 39)
                })),
                text_color: if light {
                    Color::from_rgb8(49, 42, 31)
                } else {
                    Color::from_rgb8(245, 234, 208)
                },
                border: Border {
                    color: Color::from_rgb8(116, 103, 75),
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..Default::default()
            }
        }
    })
    .into()
}

fn server_state_text(server: &ServerItem) -> String {
    match server.up {
        Some(true) => "Server reachable".to_string(),
        Some(false) => {
            if server.error.is_empty() {
                "Server unavailable".to_string()
            } else {
                human_server_error(&server.error)
            }
        }
        None => "Checking".to_string(),
    }
}

fn human_server_error(error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("/api/server/metrics") || lower.contains("127.0.0.1") {
        return "Checking server status".to_string();
    }
    if lower.contains("timed out") || lower.contains("deadline") || lower.contains("timeout") {
        return "Agent unavailable".to_string();
    }
    if lower.contains("connection refused")
        || lower.contains("actively refused")
        || lower.contains("no connection could be made")
    {
        return "Agent offline".to_string();
    }
    if lower.contains("no route") || lower.contains("network is unreachable") {
        return "Network unreachable".to_string();
    }
    if error.chars().count() > 48 {
        "Server probe failed".to_string()
    } else {
        error.to_string()
    }
}

fn backend_status_text(state: &Av33) -> String {
    if state.backend_ready {
        "Local service ready".to_string()
    } else if state.backend_state.to_lowercase().contains("127.0.0.1") {
        "Local service starting".to_string()
    } else {
        human_server_error(&state.backend_state)
    }
}

fn stage_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(Color::from_rgb8(49, 42, 31)),
        background: Some(Background::Color(if light {
            Color::from_rgb8(236, 217, 170)
        } else {
            Color::from_rgb8(222, 198, 143)
        })),
        ..Default::default()
    }
}

fn map_brand_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(Color::from_rgb8(49, 42, 31)),
        background: Some(Background::Color(if light {
            Color::from_rgb8(236, 217, 170)
        } else {
            Color::from_rgb8(222, 198, 143)
        })),
        border: Border {
            color: Color::from_rgba8(68, 57, 40, 0.72),
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

fn panel_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(if light {
            Color::from_rgb8(49, 42, 31)
        } else {
            Color::from_rgb8(245, 234, 208)
        }),
        background: Some(Background::Color(if light {
            Color::from_rgb8(244, 233, 202)
        } else {
            Color::from_rgb8(38, 50, 45)
        })),
        border: Border {
            color: if light {
                Color::from_rgb8(132, 106, 66)
            } else {
                Color::from_rgba8(152, 129, 83, 0.82)
            },
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

fn right_rail_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(if light {
            Color::from_rgb8(49, 42, 31)
        } else {
            Color::from_rgb8(245, 234, 208)
        }),
        background: Some(Background::Color(if light {
            Color::from_rgba8(239, 225, 188, 0.98)
        } else {
            Color::from_rgba8(27, 39, 35, 0.98)
        })),
        border: Border {
            color: if light {
                Color::from_rgb8(128, 103, 66)
            } else {
                Color::from_rgba8(145, 120, 77, 0.68)
            },
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

fn subtle_panel_style(theme: &Theme) -> iced::widget::container::Style {
    let light = matches!(theme, Theme::Light);
    iced::widget::container::Style {
        text_color: Some(if light {
            Color::from_rgb8(55, 46, 33)
        } else {
            Color::from_rgb8(245, 234, 208)
        }),
        background: Some(Background::Color(if light {
            Color::from_rgb8(232, 216, 176)
        } else {
            Color::from_rgb8(46, 60, 53)
        })),
        border: Border {
            color: if light {
                Color::from_rgb8(132, 106, 66)
            } else {
                Color::from_rgba8(151, 126, 81, 0.62)
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

fn select_style(
    theme: &Theme,
    status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
    let light = matches!(theme, Theme::Light);
    let border_color = match status {
        iced::widget::pick_list::Status::Hovered | iced::widget::pick_list::Status::Opened => {
            Color::from_rgb8(185, 132, 64)
        }
        iced::widget::pick_list::Status::Active => Color::from_rgb8(126, 112, 80),
    };
    iced::widget::pick_list::Style {
        text_color: if light {
            Color::from_rgb8(49, 42, 31)
        } else {
            Color::from_rgb8(245, 234, 208)
        },
        placeholder_color: if light {
            Color::from_rgb8(105, 91, 65)
        } else {
            Color::from_rgb8(201, 187, 154)
        },
        handle_color: if light {
            Color::from_rgb8(62, 52, 37)
        } else {
            Color::from_rgb8(239, 220, 179)
        },
        background: Background::Color(if light {
            Color::from_rgb8(244, 233, 202)
        } else {
            Color::from_rgb8(31, 43, 39)
        }),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 7.0.into(),
        },
    }
}

fn primary_button_style(
    theme: &Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let light = matches!(theme, Theme::Light);
    let bg = match status {
        iced::widget::button::Status::Hovered => Color::from_rgb8(213, 164, 92),
        iced::widget::button::Status::Pressed => Color::from_rgb8(164, 105, 50),
        iced::widget::button::Status::Disabled => Color::from_rgb8(119, 116, 99),
        iced::widget::button::Status::Active => Color::from_rgb8(185, 132, 64),
    };
    iced::widget::button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::from_rgb8(38, 31, 22),
        border: Border {
            color: if light {
                Color::from_rgb8(132, 82, 37)
            } else {
                Color::from_rgb8(231, 198, 135)
            },
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    }
}

fn secondary_button_style(
    theme: &Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let light = matches!(theme, Theme::Light);
    let bg = match status {
        iced::widget::button::Status::Hovered => Color::from_rgb8(61, 78, 68),
        iced::widget::button::Status::Pressed => Color::from_rgb8(36, 49, 44),
        iced::widget::button::Status::Disabled => Color::from_rgb8(71, 80, 74),
        iced::widget::button::Status::Active => Color::from_rgb8(40, 55, 49),
    };
    iced::widget::button::Style {
        background: Some(Background::Color(if light {
            match status {
                iced::widget::button::Status::Hovered => Color::from_rgb8(230, 216, 179),
                iced::widget::button::Status::Pressed => Color::from_rgb8(211, 191, 147),
                iced::widget::button::Status::Disabled => Color::from_rgb8(226, 219, 199),
                iced::widget::button::Status::Active => Color::from_rgb8(242, 230, 197),
            }
        } else {
            bg
        })),
        text_color: if light {
            Color::from_rgb8(49, 42, 31)
        } else {
            Color::from_rgb8(245, 234, 208)
        },
        border: Border {
            color: if light {
                Color::from_rgb8(132, 106, 66)
            } else {
                Color::from_rgb8(151, 126, 81)
            },
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    }
}

fn atlas_menu_frame_style(_theme: &Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(Background::Color(Color::from_rgb8(222, 198, 143))),
        border: Border {
            color: Color::from_rgba8(68, 57, 40, 0.88),
            width: 1.2,
            radius: 3.0.into(),
        },
        ..Default::default()
    }
}

fn atlas_menu_button_style(
    _theme: &Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let (background, text_color, border_color) = match status {
        iced::widget::button::Status::Hovered => (
            Color::from_rgb8(47, 69, 60),
            Color::from_rgb8(255, 237, 190),
            Color::from_rgb8(196, 145, 71),
        ),
        iced::widget::button::Status::Pressed => (
            Color::from_rgb8(28, 45, 40),
            Color::from_rgb8(224, 199, 145),
            Color::from_rgb8(126, 94, 54),
        ),
        iced::widget::button::Status::Disabled => (
            Color::from_rgb8(83, 91, 76),
            Color::from_rgb8(198, 183, 145),
            Color::from_rgb8(126, 112, 79),
        ),
        iced::widget::button::Status::Active => (
            Color::from_rgb8(27, 56, 56),
            Color::from_rgb8(245, 226, 181),
            Color::from_rgb8(159, 121, 66),
        ),
    };
    iced::widget::button::Style {
        background: Some(Background::Color(background)),
        text_color,
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 2.0.into(),
        },
        ..Default::default()
    }
}

fn icon_button_style(
    theme: &Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let light = matches!(theme, Theme::Light);
    let bg = match status {
        iced::widget::button::Status::Hovered => Color::from_rgb8(43, 83, 87),
        iced::widget::button::Status::Pressed => Color::from_rgb8(27, 61, 67),
        iced::widget::button::Status::Disabled => Color::from_rgb8(66, 84, 82),
        iced::widget::button::Status::Active => Color::from_rgb8(24, 56, 64),
    };
    iced::widget::button::Style {
        background: Some(Background::Color(if light {
            match status {
                iced::widget::button::Status::Hovered => Color::from_rgb8(216, 229, 218),
                iced::widget::button::Status::Pressed => Color::from_rgb8(199, 215, 204),
                iced::widget::button::Status::Disabled => Color::from_rgb8(224, 229, 222),
                iced::widget::button::Status::Active => Color::from_rgb8(239, 241, 232),
            }
        } else {
            bg
        })),
        text_color: if light {
            Color::from_rgb8(23, 52, 58)
        } else {
            Color::from_rgb8(244, 233, 212)
        },
        border: Border {
            color: if light {
                Color::from_rgb8(112, 143, 134)
            } else {
                Color::from_rgb8(112, 148, 136)
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

fn join_task_for_server(state: &Av33, server: ServerItem) -> Task<Message> {
    let id = server.id.clone();
    Task::perform(
        api_join(
            state.backend_url.clone(),
            server,
            state.invite_key.trim().to_string(),
            state.device_id.clone(),
        ),
        move |result| Message::ServerJoinFinished(id.clone(), result),
    )
}

fn ping_task(state: &Av33) -> Task<Message> {
    if state.servers.is_empty() {
        return Task::none();
    }
    Task::batch(state.servers.iter().cloned().map(|server| {
        let id = server.id.clone();
        Task::perform(real_ping_server(server), move |result| {
            Message::PingFinished(id.clone(), result)
        })
    }))
}

async fn real_ping_server(server: ServerItem) -> Result<i64, String> {
    health_ping_server(server).await
}

async fn health_ping_server(server: ServerItem) -> Result<i64, String> {
    let url = if server.agent_url.trim().is_empty() {
        format!("http://{}:4833/health", strip_host_port(&server.host))
    } else {
        format!("{}/health", server.agent_url.trim_end_matches('/'))
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|err| err.to_string())?;
    let started = std::time::Instant::now();
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|err| format!("health ping failed: {err}"))?;
    if !response.status().is_success() {
        return Err(format!("health ping HTTP {}", response.status()));
    }
    Ok(started.elapsed().as_millis().max(1) as i64)
}

fn strip_host_port(host: &str) -> String {
    let host = host.trim();
    if host.starts_with('[') {
        return host
            .trim_start_matches('[')
            .split(']')
            .next()
            .unwrap_or(host)
            .to_string();
    }
    host.split(':').next().unwrap_or(host).to_string()
}
