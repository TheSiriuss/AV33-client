#[derive(Clone)]
struct VectorMap {
    servers: Vec<ServerItem>,
    selected_id: String,
    hover_id: Option<String>,
    drawer_open: bool,
    dragging: bool,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    country_paths: Arc<Vec<CountryPath>>,
    nautical_glyphs: Arc<Vec<NauticalGlyph>>,
}

impl VectorMap {
    fn from_state(state: &Av33) -> Self {
        Self {
            servers: state.servers.clone(),
            selected_id: state.selected_server_id.clone(),
            hover_id: state.map_hover.clone(),
            drawer_open: state.drawer_open,
            dragging: state.map_drag.is_some(),
            zoom: state.map_zoom,
            pan_x: state.map_pan_x,
            pan_y: state.map_pan_y,
            country_paths: state.country_paths.clone(),
            nautical_glyphs: state.nautical_glyphs.clone(),
        }
    }

    fn wrapped_map_rects(&self, bounds: Rectangle) -> Vec<Rectangle> {
        wrapped_map_rects_for(bounds, self.zoom, self.pan_x, self.pan_y)
    }

    fn server_point(&self, server: &ServerItem, rect: Rectangle) -> Point {
        let x = (((server.lon.clamp(-180.0, 180.0) + 180.0) / 360.0) as f32) * rect.width + rect.x;
        let y = (((90.0 - server.lat.clamp(-90.0, 90.0)) / 180.0) as f32)
            * (MAP_PROJECTED_HEIGHT / MAP_WIDTH)
            * rect.width
            + rect.y;
        Point::new(x, y.min(rect.y + rect.height))
    }

    fn hit_server(&self, position: Point, bounds: Rectangle) -> Option<String> {
        self.wrapped_map_rects(bounds).iter().find_map(|rect| {
            self.servers.iter().find_map(|server| {
                let point = self.server_point(server, *rect);
                let dx = point.x - position.x;
                let dy = point.y - position.y;
                if (dx * dx + dy * dy).sqrt() <= 16.0 {
                    Some(server.id.clone())
                } else {
                    None
                }
            })
        })
    }

    fn country_at(&self, position: Point, bounds: Rectangle) -> Option<String> {
        self.wrapped_map_rects(bounds).iter().find_map(|rect| {
            if position.x < rect.x
                || position.y < rect.y
                || position.x > rect.x + rect.width
                || position.y > rect.y + rect.height
            {
                return None;
            }
            let svg_x = (position.x - rect.x) / rect.width * MAP_WIDTH;
            let svg_y = (position.y - rect.y) / rect.height * MAP_VISIBLE_HEIGHT;
            self.country_paths
                .iter()
                .filter(|country| {
                    rect_contains(country.bounds, svg_x, svg_y)
                        && point_in_country(country, svg_x, svg_y)
                })
                .min_by(|a, b| {
                    let area_a = a.bounds.width() * a.bounds.height();
                    let area_b = b.bounds.width() * b.bounds.height();
                    area_a
                        .partial_cmp(&area_b)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|country| country.name.clone())
        })
    }

    fn hovered_country(&self) -> Option<&CountryPath> {
        let name = self.hover_id.as_deref()?;
        if self.servers.iter().any(|server| server.id == name) {
            return None;
        }
        self.country_paths
            .iter()
            .find(|country| country.name == name)
    }
}

#[derive(Default)]
struct VectorMapState {
    chrome: canvas::Cache<Renderer>,
}

impl Widget<Message, Theme, Renderer> for VectorMap {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<VectorMapState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(VectorMapState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn on_event(
        &mut self,
        _tree: &mut Tree,
        event: iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let bounds = layout.bounds();
        let Some(position) = cursor.position_in(bounds) else {
            if self.hover_id.is_some() {
                shell.publish(Message::MapHover(None));
            }
            return event::Status::Ignored;
        };

        // The drawer is an opaque overlay over the left side of the map. Keep
        // the map interactive everywhere else, but do not let hover/drag/zoom
        // events leak through the panel itself.
        if self.drawer_open && position.x <= DRAWER_HIT_WIDTH {
            if self.hover_id.is_some() {
                shell.publish(Message::MapHover(None));
            }
            return event::Status::Captured;
        }

        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(id) = self.hit_server(position, bounds) {
                    shell.publish(Message::ServerPicked(id));
                } else {
                    shell.publish(Message::MapPressed(position));
                }
                event::Status::Captured
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                shell.publish(Message::MapReleased);
                event::Status::Captured
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if self.dragging {
                    shell.publish(Message::MapMoved(position));
                    event::Status::Captured
                } else {
                    let hover = self
                        .hit_server(position, bounds)
                        .or_else(|| self.country_at(position, bounds));
                    if hover != self.hover_id {
                        shell.publish(Message::MapHover(hover));
                    }
                    event::Status::Ignored
                }
            }
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                shell.publish(Message::MapScrolled {
                    delta,
                    cursor: position,
                    viewport: bounds.size(),
                });
                event::Status::Captured
            }
            _ => event::Status::Ignored,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if bounds.width < 1.0 || bounds.height < 1.0 {
            return;
        }

        let state = tree.state.downcast_ref::<VectorMapState>();
        let map_rects = self.wrapped_map_rects(bounds);
        let hovered_country = self.hovered_country();
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let chrome = state.chrome.draw(renderer, bounds.size(), |frame| {
            draw_atlas_frame(frame, bounds.size(), &self.nautical_glyphs);
        });

        let cursor_position = cursor.position_in(bounds);
        let mut server_tooltip: Option<(f32, Point, String)> = None;
        for map_rect in &map_rects {
            if let Some(country) = hovered_country {
                draw_country_highlight(&mut frame, country, *map_rect);
            }
            for server in &self.servers {
                let point = self.server_point(server, *map_rect);
                if point.x < -24.0
                    || point.x > bounds.width + 24.0
                    || point.y < -24.0
                    || point.y > bounds.height + 24.0
                {
                    continue;
                }
                let hovered = self.hover_id.as_deref() == Some(server.id.as_str());
                draw_server_marker(
                    &mut frame,
                    point,
                    server.id == self.selected_id,
                    hovered,
                    server.up,
                );
                if hovered {
                    let distance = cursor_position
                        .map(|cursor| {
                            let dx = point.x - cursor.x;
                            let dy = point.y - cursor.y;
                            (dx * dx + dy * dy).sqrt()
                        })
                        .unwrap_or(f32::MAX);
                    if server_tooltip
                        .as_ref()
                        .is_none_or(|(best, _, _)| distance < *best)
                    {
                        server_tooltip = Some((
                            distance,
                            Point::new(point.x + 13.0, point.y + 13.0),
                            format!("{} - {}, {}", server.name, server.city, server.country),
                        ));
                    }
                }
            }
        }

        if let Some((_, position, label)) = server_tooltip {
            draw_tooltip(&mut frame, position, &label);
        } else if let (Some(label), Some(cursor_position)) =
            (self.hover_id.as_deref(), cursor_position)
        {
            if !self.servers.iter().any(|server| server.id == label) {
                draw_tooltip(
                    &mut frame,
                    Point::new(cursor_position.x + 13.0, cursor_position.y + 13.0),
                    &country_display_name(label),
                );
            }
        }

        let interactive = frame.into_geometry();
        renderer.with_layer(bounds, |renderer| {
            renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| {
                renderer.draw_geometry(interactive);
            });
        });
        renderer.with_layer(bounds, |renderer| {
            renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| {
                renderer.draw_geometry(chrome);
            });
        });
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        mouse::Interaction::default()
    }
}

fn canvas_path_from_tiny_scaled(
    path: &TinyPath,
    x: f32,
    y: f32,
    scale_x: f32,
    scale_y: f32,
) -> canvas::Path {
    let point =
        |source: tiny_skia::Point| Point::new(x + source.x * scale_x, y + source.y * scale_y);
    canvas::Path::new(|builder| {
        for segment in path.segments() {
            match segment {
                PathSegment::MoveTo(source) => builder.move_to(point(source)),
                PathSegment::LineTo(source) => builder.line_to(point(source)),
                PathSegment::QuadTo(control, source) => {
                    builder.quadratic_curve_to(point(control), point(source))
                }
                PathSegment::CubicTo(control_a, control_b, point) => builder.bezier_curve_to(
                    Point::new(x + control_a.x * scale_x, y + control_a.y * scale_y),
                    Point::new(x + control_b.x * scale_x, y + control_b.y * scale_y),
                    Point::new(x + point.x * scale_x, y + point.y * scale_y),
                ),
                PathSegment::Close => builder.close(),
            }
        }
    })
}

fn draw_country_highlight(
    frame: &mut canvas::Frame<Renderer>,
    country: &CountryPath,
    map_rect: Rectangle,
) {
    let path = canvas_path_from_tiny_scaled(
        &country.path,
        map_rect.x,
        map_rect.y,
        map_rect.width / MAP_WIDTH,
        map_rect.height / MAP_VISIBLE_HEIGHT,
    );
    frame.fill(
        &path,
        canvas::Fill {
            style: canvas::Style::Solid(Color::from_rgba8(163, 70, 42, 0.28)),
            rule: canvas::fill::Rule::EvenOdd,
        },
    );
    frame.stroke(
        &path,
        canvas::Stroke::default()
            .with_width(1.35)
            .with_color(Color::from_rgb8(142, 58, 35)),
    );
}

fn draw_server_marker(
    frame: &mut canvas::Frame<Renderer>,
    point: Point,
    selected: bool,
    hovered: bool,
    up: Option<bool>,
) {
    let active = selected || hovered;
    let color = if up == Some(false) {
        Color::from_rgb8(191, 65, 72)
    } else {
        Color::from_rgb8(46, 154, 105)
    };
    let halo = canvas::Path::circle(point, if active { 14.0 } else { 10.0 });
    frame.fill(&halo, Color { a: 0.22, ..color });

    let ring = canvas::Path::circle(point, if active { 6.2 } else { 4.8 });
    frame.fill(&ring, color);
    frame.stroke(
        &ring,
        canvas::Stroke::default()
            .with_width(if active { 1.7 } else { 1.1 })
            .with_color(Color::from_rgb8(255, 248, 231)),
    );

    let dot = canvas::Path::circle(point, if active { 3.0 } else { 2.3 });
    frame.fill(&dot, Color::from_rgb8(255, 248, 231));
}

fn draw_atlas_frame(frame: &mut canvas::Frame<Renderer>, size: Size, glyphs: &[NauticalGlyph]) {
    if size.width < 180.0 || size.height < 160.0 {
        return;
    }
    let ink = Color::from_rgba8(54, 45, 31, 0.74);
    for (inset, width) in [(7.0, 1.45), (11.0, 0.62)] {
        let border = canvas::Path::rectangle(
            Point::new(inset, inset),
            Size::new(size.width - inset * 2.0, size.height - inset * 2.0),
        );
        frame.stroke(
            &border,
            canvas::Stroke::default().with_width(width).with_color(ink),
        );
    }

    let Some(corner) = glyphs.get(5) else {
        return;
    };
    let width = (size.width.min(size.height) * 0.14).clamp(55.0, 88.0);
    let scale = width / corner.width.max(1.0);
    let margin = 9.0;
    let placements = [
        (margin, margin, scale, scale),
        (size.width - margin, margin, -scale, scale),
        (margin, size.height - margin, scale, -scale),
        (size.width - margin, size.height - margin, -scale, -scale),
    ];
    for (x, y, scale_x, scale_y) in placements {
        for source in &corner.paths {
            let path = canvas_path_from_tiny_scaled(&source.path, x, y, scale_x, scale_y);
            frame.fill(
                &path,
                canvas::Fill {
                    style: canvas::Style::Solid(ink),
                    rule: canvas::fill::Rule::EvenOdd,
                },
            );
        }
    }
}

fn country_display_name(name: &str) -> String {
    match name {
        "Canada" => "Canada (51-й штат США)".to_string(),
        "Taiwan" => "Taiwan (China)".to_string(),
        other => other.to_string(),
    }
}

fn draw_tooltip(frame: &mut canvas::Frame<Renderer>, position: Point, label: &str) {
    let width = (label.len() as f32 * 7.2).clamp(140.0, 290.0);
    let rect = canvas::Path::rectangle(position, Size::new(width, 32.0));
    frame.fill(&rect, Color::from_rgba8(29, 40, 36, 0.97));
    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_width(1.0)
            .with_color(Color::from_rgb8(185, 132, 64)),
    );
    frame.fill_text(canvas::Text {
        content: label.to_string(),
        position: Point::new(position.x + 10.0, position.y + 8.0),
        color: Color::from_rgb8(245, 234, 208),
        size: Pixels(13.0),
        line_height: LineHeight::Relative(1.1),
        font: iced::Font::default(),
        horizontal_alignment: alignment::Horizontal::Left,
        vertical_alignment: alignment::Vertical::Top,
        shaping: Shaping::Basic,
    });
}

fn extract_country_paths(html: &str) -> Vec<CountryPath> {
    let Some(start) = html.find("<svg class=\"world-map\"") else {
        return Vec::new();
    };
    let Some(end) = html[start..].find("</svg>") else {
        return Vec::new();
    };
    let svg = &html[start..start + end + "</svg>".len()];
    let mut countries = Vec::new();
    let mut rest = svg;
    while let Some(path_start_rel) = rest.find("<path") {
        rest = &rest[path_start_rel..];
        let Some(path_end_rel) = rest.find('>') else {
            break;
        };
        let tag = &rest[..path_end_rel + 1];
        let label = attr_value(tag, "aria-label");
        let data = attr_value(tag, "d");
        if let (Some(name), Some(data)) = (label, data) {
            if name != "Antarctica" {
                if let Some((path, rings)) = parse_svg_path(&data) {
                    countries.push(CountryPath {
                        name,
                        bounds: path.bounds(),
                        path,
                        rings,
                    });
                }
            }
        }
        rest = &rest[path_end_rel + 1..];
    }
    countries
}

fn load_nautical_glyphs() -> Vec<NauticalGlyph> {
    NAUTICAL_SVGS
        .into_iter()
        .zip(NAUTICAL_SIZES)
        .map(|(source, (width, _height))| NauticalGlyph {
            paths: extract_nautical_paths(source),
            width,
        })
        .collect()
}

fn extract_nautical_paths(svg: &str) -> Vec<NauticalPath> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default())
        .expect("embedded nautical SVG must parse");
    let mut paths = Vec::new();
    collect_nautical_paths(tree.root(), &mut paths);
    paths
}

fn collect_nautical_paths(group: &usvg::Group, output: &mut Vec<NauticalPath>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => collect_nautical_paths(group, output),
            usvg::Node::Path(path) => {
                if !path.is_visible() {
                    continue;
                }
                let Some(data) = path.data().clone().transform(path.abs_transform()) else {
                    continue;
                };
                let fill_opacity = path.fill().map(|fill| fill.opacity().get());
                let stroke_opacity = path.stroke().map(|stroke| stroke.opacity().get());
                let stroke_width = path
                    .stroke()
                    .map(|stroke| stroke.width().get())
                    .unwrap_or_default();
                let even_odd = path
                    .fill()
                    .is_some_and(|fill| fill.rule() == usvg::FillRule::EvenOdd);
                output.push(NauticalPath {
                    path: data,
                    fill_opacity,
                    stroke_opacity,
                    stroke_width,
                    even_odd,
                });
            }
            _ => {}
        }
    }
}

fn attr_value(tag: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')?;
    Some(tag[start..start + end].to_string())
}

fn parse_svg_path(data: &str) -> Option<(TinyPath, CountryRings)> {
    let mut builder = TinyPathBuilder::new();
    let mut rings = Vec::new();
    let mut ring: Vec<(f32, f32)> = Vec::new();
    let mut current = (0.0_f32, 0.0_f32);
    let mut start = (0.0_f32, 0.0_f32);
    for segment in svgtypes::SimplifyingPathParser::from(data) {
        match segment.ok()? {
            svgtypes::SimplePathSegment::MoveTo { x, y } => {
                finish_ring(&mut rings, &mut ring);
                current = (x as f32, y as f32);
                start = current;
                ring.push(current);
                builder.move_to(current.0, current.1);
            }
            svgtypes::SimplePathSegment::LineTo { x, y } => {
                current = (x as f32, y as f32);
                ring.push(current);
                builder.line_to(current.0, current.1);
            }
            svgtypes::SimplePathSegment::Quadratic { x1, y1, x, y } => {
                let control = (x1 as f32, y1 as f32);
                let end = (x as f32, y as f32);
                for step in 1..=8 {
                    let t = step as f32 / 8.0;
                    ring.push(quad_point(current, control, end, t));
                }
                builder.quad_to(control.0, control.1, end.0, end.1);
                current = end;
            }
            svgtypes::SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                let control_a = (x1 as f32, y1 as f32);
                let control_b = (x2 as f32, y2 as f32);
                let end = (x as f32, y as f32);
                for step in 1..=12 {
                    let t = step as f32 / 12.0;
                    ring.push(cubic_point(current, control_a, control_b, end, t));
                }
                builder.cubic_to(
                    control_a.0,
                    control_a.1,
                    control_b.0,
                    control_b.1,
                    end.0,
                    end.1,
                );
                current = end;
            }
            svgtypes::SimplePathSegment::ClosePath => {
                builder.close();
                if !same_point(current, start) {
                    ring.push(start);
                }
                finish_ring(&mut rings, &mut ring);
                current = start;
            }
        }
    }
    finish_ring(&mut rings, &mut ring);
    builder.finish().map(|path| (path, rings))
}

fn finish_ring(rings: &mut Vec<Vec<(f32, f32)>>, ring: &mut Vec<(f32, f32)>) {
    if ring.len() > 2 {
        rings.push(std::mem::take(ring));
    } else {
        ring.clear();
    }
}

fn same_point(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
}

fn quad_point(start: (f32, f32), control: (f32, f32), end: (f32, f32), t: f32) -> (f32, f32) {
    let mt = 1.0 - t;
    (
        mt * mt * start.0 + 2.0 * mt * t * control.0 + t * t * end.0,
        mt * mt * start.1 + 2.0 * mt * t * control.1 + t * t * end.1,
    )
}

fn cubic_point(
    start: (f32, f32),
    control_a: (f32, f32),
    control_b: (f32, f32),
    end: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let mt = 1.0 - t;
    (
        mt * mt * mt * start.0
            + 3.0 * mt * mt * t * control_a.0
            + 3.0 * mt * t * t * control_b.0
            + t * t * t * end.0,
        mt * mt * mt * start.1
            + 3.0 * mt * mt * t * control_a.1
            + 3.0 * mt * t * t * control_b.1
            + t * t * t * end.1,
    )
}

fn point_in_country(country: &CountryPath, x: f32, y: f32) -> bool {
    let mut inside = false;
    for ring in &country.rings {
        if point_in_ring(ring, x, y) {
            inside = !inside;
        }
    }
    inside
}

fn point_in_ring(ring: &[(f32, f32)], x: f32, y: f32) -> bool {
    if ring.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut previous = ring[ring.len() - 1];
    for &current in ring {
        let crosses = (current.1 > y) != (previous.1 > y);
        if crosses {
            let intersection_x =
                (previous.0 - current.0) * (y - current.1) / (previous.1 - current.1) + current.0;
            if x < intersection_x {
                inside = !inside;
            }
        }
        previous = current;
    }
    inside
}

fn rect_contains(rect: tiny_skia::Rect, x: f32, y: f32) -> bool {
    x >= rect.left() && x <= rect.right() && y >= rect.top() && y <= rect.bottom()
}
