#[derive(Clone)]
struct CountryPath {
    name: String,
    path: TinyPath,
    bounds: tiny_skia::Rect,
    rings: CountryRings,
}

#[derive(Clone)]
struct NauticalGlyph {
    paths: Vec<NauticalPath>,
    width: f32,
}

#[derive(Clone)]
struct NauticalPath {
    path: TinyPath,
    fill_opacity: Option<f32>,
    stroke_opacity: Option<f32>,
    stroke_width: f32,
    even_odd: bool,
}

#[derive(Clone, Copy)]
struct NauticalPlacement {
    glyph: usize,
    x: f32,
    y: f32,
    width: f32,
    opacity: f32,
}

const fn atlas_x(longitude: f32) -> f32 {
    (longitude + 180.0) / 360.0 * MAP_WIDTH
}

const fn atlas_y(latitude: f32) -> f32 {
    (90.0 - latitude) / 180.0 * MAP_PROJECTED_HEIGHT
}

const NAUTICAL_PLACEMENTS: &[NauticalPlacement] = &[
    // North Atlantic merchant route.
    NauticalPlacement {
        glyph: 0,
        x: atlas_x(-48.0),
        y: atlas_y(28.0),
        width: 64.0,
        opacity: 0.70,
    },
    // Indian Ocean merchant route.
    NauticalPlacement {
        glyph: 9,
        x: atlas_x(74.0),
        y: atlas_y(-27.0),
        width: 78.0,
        opacity: 0.66,
    },
    // North Sea cargo route.
    NauticalPlacement {
        glyph: 7,
        x: atlas_x(-145.0),
        y: atlas_y(45.0),
        width: 54.0,
        opacity: 0.66,
    },
    // Central Pacific warship route.
    NauticalPlacement {
        glyph: 8,
        x: atlas_x(-126.0),
        y: atlas_y(-5.0),
        width: 124.0,
        opacity: 0.72,
    },
    // Open North Pacific.
    NauticalPlacement {
        glyph: 1,
        x: atlas_x(-165.0),
        y: atlas_y(-20.0),
        width: 75.0,
        opacity: 0.62,
    },
    // South Atlantic, clear of the coasts.
    NauticalPlacement {
        glyph: 2,
        x: atlas_x(-18.0),
        y: atlas_y(-34.0),
        width: 70.0,
        opacity: 0.58,
    },
    // South Pacific.
    NauticalPlacement {
        glyph: 3,
        x: atlas_x(-132.0),
        y: atlas_y(-36.0),
        width: 72.0,
        opacity: 0.60,
    },
    // Indian Ocean chart ornament.
    NauticalPlacement {
        glyph: 4,
        x: atlas_x(92.0),
        y: atlas_y(-38.0),
        width: 64.0,
        opacity: 0.58,
    },
    // Dense but quiet wave fields, each kept in open water.
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-170.0),
        y: atlas_y(48.0),
        width: 36.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-145.0),
        y: atlas_y(8.0),
        width: 44.0,
        opacity: 0.22,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-118.0),
        y: atlas_y(-13.0),
        width: 34.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-157.0),
        y: atlas_y(-30.0),
        width: 48.0,
        opacity: 0.21,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-116.0),
        y: atlas_y(-47.0),
        width: 39.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-71.0),
        y: atlas_y(55.0),
        width: 33.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-25.0),
        y: atlas_y(29.0),
        width: 45.0,
        opacity: 0.22,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-52.0),
        y: atlas_y(8.0),
        width: 31.0,
        opacity: 0.16,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-34.0),
        y: atlas_y(-16.0),
        width: 42.0,
        opacity: 0.20,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-13.0),
        y: atlas_y(-51.0),
        width: 37.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(43.0),
        y: atlas_y(8.0),
        width: 30.0,
        opacity: 0.16,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(69.0),
        y: atlas_y(-8.0),
        width: 45.0,
        opacity: 0.21,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(101.0),
        y: atlas_y(-29.0),
        width: 33.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(126.0),
        y: atlas_y(-43.0),
        width: 48.0,
        opacity: 0.20,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(158.0),
        y: atlas_y(39.0),
        width: 36.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(154.0),
        y: atlas_y(-12.0),
        width: 41.0,
        opacity: 0.20,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-151.0),
        y: atlas_y(-54.0),
        width: 34.0,
        opacity: 0.15,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-69.0),
        y: atlas_y(-55.0),
        width: 43.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(24.0),
        y: atlas_y(-54.0),
        width: 36.0,
        opacity: 0.16,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(139.0),
        y: atlas_y(-54.0),
        width: 44.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-138.0),
        y: atlas_y(38.0),
        width: 35.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-176.0),
        y: atlas_y(-18.0),
        width: 28.0,
        opacity: 0.15,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-92.0),
        y: atlas_y(-33.0),
        width: 38.0,
        opacity: 0.19,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-48.0),
        y: atlas_y(45.0),
        width: 29.0,
        opacity: 0.15,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(-8.0),
        y: atlas_y(3.0),
        width: 27.0,
        opacity: 0.14,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(52.0),
        y: atlas_y(-24.0),
        width: 39.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(62.0),
        y: atlas_y(14.0),
        width: 31.0,
        opacity: 0.16,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(89.0),
        y: atlas_y(8.0),
        width: 34.0,
        opacity: 0.17,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(110.0),
        y: atlas_y(-18.0),
        width: 36.0,
        opacity: 0.18,
    },
    NauticalPlacement {
        glyph: 6,
        x: atlas_x(176.0),
        y: atlas_y(18.0),
        width: 30.0,
        opacity: 0.16,
    },
];

const NAUTICAL_FEATURE_COUNT: usize = 8;

fn ocean_wave_placements() -> Vec<NauticalPlacement> {
    let mut placements = Vec::with_capacity(286);
    for row in 0..13_u32 {
        for column in 0..22_u32 {
            let seed = row * 37 + column * 19;
            placements.push(NauticalPlacement {
                glyph: 6,
                x: 18.0 + column as f32 * 45.5 + (seed % 11) as f32 - 5.0,
                y: 28.0 + row as f32 * 31.0 + ((seed / 3) % 9) as f32 - 4.0,
                width: 25.0 + (seed % 12) as f32,
                opacity: 0.14 + (seed % 6) as f32 * 0.016,
            });
        }
    }
    placements
}

type CountryRings = Vec<Vec<(f32, f32)>>;

fn nautical_placement_bounds(placement: &NauticalPlacement) -> Option<(f32, f32, f32, f32)> {
    let (source_width, source_height) = *NAUTICAL_SIZES.get(placement.glyph)?;
    let scale = placement.width / source_width.max(1.0);
    let height = source_height * scale;
    Some((
        placement.x - placement.width / 2.0,
        placement.y - height / 2.0,
        placement.x + placement.width / 2.0,
        placement.y + height / 2.0,
    ))
}

fn nautical_placement_is_open_water(
    placement: &NauticalPlacement,
    countries: &[CountryPath],
) -> bool {
    let Some((left, top, right, bottom)) = nautical_placement_bounds(placement) else {
        return false;
    };
    let margin = 3.0;
    let left = left - margin;
    let top = top - margin;
    let right = right + margin;
    let bottom = bottom + margin;

    for country in countries {
        let bounds = country.bounds;
        if bounds.right() < left
            || bounds.left() > right
            || bounds.bottom() < top
            || bounds.top() > bottom
        {
            continue;
        }

        if country
            .rings
            .iter()
            .flatten()
            .any(|&(x, y)| x >= left && x <= right && y >= top && y <= bottom)
        {
            return false;
        }

        for sample_y in 0..=8 {
            let y = top + (bottom - top) * sample_y as f32 / 8.0;
            for sample_x in 0..=12 {
                let x = left + (right - left) * sample_x as f32 / 12.0;
                if point_in_country(country, x, y) {
                    return false;
                }
            }
        }
    }
    true
}

fn map_rect_for(bounds: Rectangle, zoom: f32, pan_x: f32, pan_y: f32) -> Rectangle {
    let max_width = (bounds.width - 132.0).max(320.0);
    let max_height = (bounds.height - 190.0).max(220.0);
    let aspect = MAP_WIDTH / MAP_VISIBLE_HEIGHT;
    let mut width = max_width;
    let mut height = width / aspect;
    if height > max_height {
        height = max_height;
        width = height * aspect;
    }
    width *= zoom;
    height *= zoom;
    Rectangle {
        x: (bounds.width - width) / 2.0 + pan_x,
        y: (bounds.height - height) / 2.0 + pan_y + 4.0,
        width,
        height,
    }
}

#[cfg(test)]
fn zoom_toward_cursor(
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    amount: f32,
    cursor: Point,
    viewport: Size,
) -> (f32, f32, f32) {
    let next_zoom = (zoom + amount).clamp(0.75, 4.25);
    zoom_toward_cursor_to(zoom, next_zoom, pan_x, pan_y, cursor, viewport)
}

fn zoom_toward_cursor_to(
    zoom: f32,
    next_zoom: f32,
    pan_x: f32,
    pan_y: f32,
    cursor: Point,
    viewport: Size,
) -> (f32, f32, f32) {
    if (next_zoom - zoom).abs() < f32::EPSILON {
        return (zoom, pan_x, pan_y);
    }

    let bounds = Rectangle::with_size(viewport);
    let before = map_rect_for(bounds, zoom, pan_x, pan_y);
    let anchor_x = (cursor.x - before.x) / before.width;
    let anchor_y = (cursor.y - before.y) / before.height;
    let centered_after = map_rect_for(bounds, next_zoom, 0.0, 0.0);
    let next_pan_x = cursor.x - centered_after.x - anchor_x * centered_after.width;
    let next_pan_y = cursor.y - centered_after.y - anchor_y * centered_after.height;
    (next_zoom, next_pan_x, next_pan_y)
}

fn wrapped_map_rects_for(bounds: Rectangle, zoom: f32, pan_x: f32, pan_y: f32) -> Vec<Rectangle> {
    let base = map_rect_for(bounds, zoom, pan_x, pan_y);
    if base.width <= 0.0 {
        return vec![base];
    }
    let first = ((-base.x) / base.width).floor() as i32;
    let last = ((bounds.width - base.x) / base.width).ceil() as i32;
    (first..=last)
        .map(|offset| Rectangle {
            x: base.x + offset as f32 * base.width,
            ..base
        })
        .filter(|rect| rect.x < bounds.width && rect.x + rect.width > 0.0)
        .take(3)
        .collect()
}
