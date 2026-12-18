//! The icons, drawn rather than shipped: thin outlines on a grid of 16 by 16.

use std::f32::consts::TAU;

use eframe::egui::{Align2, Color32, FontId, Pos2, Shape, Stroke, pos2};

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    New,
    Open,
    Disconnect,
    Reconnect,
    Properties,
    Terminal,
    Transfer,
    TabGroup,
    Arrange,
    FullScreen,
    Options,
    Help,
    TabManager,
    SessionManager,
    QuickCommands,
    /// A folder of the session manager.
    Folder,
    /// A session of the session manager.
    Session,
    File,
    Lock,
    Close,
    Left,
    Right,
    Up,
    Chevron,
    Search,
    Plus,
    Compose,
    Key,
    /// A pin that keeps a panel open, or one that lets it hide.
    Pin,
    PinOn,
    /// SSH port forwarding / tunneling.
    Tunnel,
    /// Session logging / recording.
    Log,
}

/// Draw `icon` in a square of `size` points around `center`.
pub fn paint(painter: &eframe::egui::Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let unit = size / 16.0;
    let at = |x: f32, y: f32| pos2(center.x + (x - 8.0) * unit, center.y + (y - 8.0) * unit);
    let line = Stroke::new(1.3 * unit, color);
    let faint = Stroke::new(1.1 * unit, color);
    let white = Stroke::new(1.3 * unit, Color32::WHITE);
    let points = |shape: &[(f32, f32)]| shape.iter().map(|&(x, y)| at(x, y)).collect::<Vec<_>>();
    let path = |shape: &[(f32, f32)], stroke| Shape::line(points(shape), stroke);
    let outline = |shape: &[(f32, f32)], stroke| Shape::closed_line(points(shape), stroke);
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| outline(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], line);
    let ring = |x: f32, y: f32, radius: f32| Shape::circle_stroke(at(x, y), radius * unit, line);
    let disc = |x: f32, y: f32, radius: f32| Shape::circle_filled(at(x, y), radius * unit, color);
    let fill = |shape: &[(f32, f32)], color| Shape::convex_polygon(points(shape), color, Stroke::NONE);

    let shapes: Vec<Shape> = match icon {
        Icon::New => vec![rect(2.0, 3.0, 11.0, 11.0), path(&[(12.5, 9.0), (12.5, 15.0)], line), path(&[(9.5, 12.0), (15.5, 12.0)], line)],
        Icon::Open => vec![outline(&[(2.0, 4.0), (6.0, 4.0), (7.5, 6.0), (14.0, 6.0), (14.0, 13.0), (2.0, 13.0)], line)],
        Icon::Disconnect | Icon::Reconnect => {
            let mut shapes = vec![path(&[(6.0, 2.5), (6.0, 5.5)], line), path(&[(10.0, 2.5), (10.0, 5.5)], line), rect(4.5, 5.5, 11.5, 10.0), path(&[(8.0, 10.0), (8.0, 13.5)], line)];
            if icon == Icon::Disconnect {
                shapes.push(path(&[(1.5, 1.5), (14.5, 14.5)], line));
            }
            shapes
        },
        Icon::Properties => vec![
            rect(2.0, 3.0, 13.0, 12.0),
            path(&[(2.0, 6.0), (13.0, 6.0)], line),
            ring(11.5, 10.5, 1.5),
            path(&[(11.5, 7.8), (11.5, 9.0)], faint),
            path(&[(11.5, 12.0), (11.5, 13.2)], faint),
            path(&[(8.8, 10.5), (10.0, 10.5)], faint),
            path(&[(13.0, 10.5), (14.2, 10.5)], faint),
        ],
        Icon::TabGroup => vec![rect(2.0, 3.0, 14.0, 13.0), path(&[(2.0, 8.0), (14.0, 8.0)], line), path(&[(8.0, 3.0), (8.0, 13.0)], line)],
        Icon::Arrange => vec![rect(2.0, 4.0, 7.5, 12.0), rect(8.5, 4.0, 14.0, 12.0)],
        Icon::FullScreen => vec![
            path(&[(2.0, 6.0), (2.0, 2.0), (6.0, 2.0)], line),
            path(&[(10.0, 2.0), (14.0, 2.0), (14.0, 6.0)], line),
            path(&[(14.0, 10.0), (14.0, 14.0), (10.0, 14.0)], line),
            path(&[(6.0, 14.0), (2.0, 14.0), (2.0, 10.0)], line),
        ],
        Icon::Options => {
            let mut shapes = vec![ring(8.0, 8.0, 4.4), ring(8.0, 8.0, 1.7)];
            for tooth in 0..8 {
                let angle = tooth as f32 * TAU / 8.0;
                let (cos, sin) = (angle.cos(), angle.sin());
                shapes.push(path(&[(8.0 + 3.9 * cos, 8.0 + 3.9 * sin), (8.0 + 6.2 * cos, 8.0 + 6.2 * sin)], line));
            }
            shapes
        },
        Icon::Help => {
            painter.text(center, Align2::CENTER_CENTER, "?", FontId::proportional(size * 0.95), color);
            vec![ring(8.0, 8.0, 7.2)]
        },
        Icon::TabManager => vec![
            outline(&[(2.0, 12.0), (2.0, 2.0), (7.0, 2.0), (7.0, 4.0), (14.0, 4.0), (14.0, 12.0)], line),
            path(&[(4.0, 7.0), (12.0, 7.0)], faint),
            path(&[(4.0, 10.0), (10.0, 10.0)], faint),
        ],
        Icon::SessionManager => vec![
            path(&[(3.0, 4.5), (3.0, 12.5)], faint),
            path(&[(3.0, 8.5), (6.0, 8.5)], faint),
            path(&[(3.0, 12.5), (6.0, 12.5)], faint),
            disc(3.0, 4.5, 1.3),
            disc(3.0, 8.5, 1.3),
            disc(3.0, 12.5, 1.3),
            path(&[(6.0, 4.5), (13.0, 4.5)], faint),
            path(&[(9.0, 8.5), (13.0, 8.5)], faint),
            path(&[(9.0, 12.5), (13.0, 12.5)], faint),
        ],
        Icon::QuickCommands => vec![outline(&[(9.5, 1.5), (3.5, 9.0), (7.5, 9.0), (6.5, 14.5), (12.5, 6.5), (8.5, 6.5)], line)],
        Icon::Folder => {
            let fill_col = Color32::from_rgb(0xf2, 0xb8, 0x4b);
            let edge = Stroke::new(1.0 * unit, Color32::from_rgb(0xc4, 0x86, 0x1c));
            vec![
                fill(&[(1.5, 5.2), (14.5, 5.2), (14.5, 13.0), (1.5, 13.0)], fill_col),
                fill(&[(1.5, 3.2), (6.0, 3.2), (7.5, 5.2), (7.5, 6.0), (1.5, 6.0)], fill_col),
                outline(&[(1.5, 3.2), (6.0, 3.2), (7.5, 5.2), (14.5, 5.2), (14.5, 13.0), (1.5, 13.0)], edge),
            ]
        },
        // A pushpin: its head, its body and its needle. One that holds is filled.
        Icon::Pin | Icon::PinOn => {
            let mut shapes = vec![
                outline(&[(5.3, 2.5), (10.7, 2.5), (9.6, 7.6), (6.4, 7.6)], line),
                path(&[(4.0, 2.5), (12.0, 2.5)], Stroke::new(1.6 * unit, color)),
                path(&[(8.0, 7.6), (8.0, 14.0)], line),
            ];
            if icon == Icon::PinOn {
                shapes.push(fill(&[(6.0, 3.4), (10.0, 3.4), (9.1, 6.7), (6.9, 6.7)], color));
            }
            shapes
        },
        Icon::File => vec![
            outline(&[(3.0, 1.5), (9.5, 1.5), (13.0, 5.0), (13.0, 14.5), (3.0, 14.5)], line),
            path(&[(9.5, 1.5), (9.5, 5.0), (13.0, 5.0)], faint),
        ],
        Icon::Session => vec![
            Shape::rect_filled(eframe::egui::Rect::from_min_max(at(1.5, 2.5), at(14.5, 13.5)), 2.5 * unit, color),
            path(&[(4.2, 5.5), (7.0, 8.0), (4.2, 10.5)], white),
            path(&[(8.0, 10.5), (11.8, 10.5)], white),
        ],
        Icon::Lock => vec![Shape::line(arc(at(8.0, 7.2), 2.6 * unit, std::f32::consts::PI, TAU), line), rect(3.5, 7.2, 12.5, 13.5)],
        Icon::Close => vec![path(&[(4.0, 4.0), (12.0, 12.0)], line), path(&[(12.0, 4.0), (4.0, 12.0)], line)],
        Icon::Left => vec![path(&[(10.0, 3.0), (5.0, 8.0), (10.0, 13.0)], line)],
        Icon::Right => vec![path(&[(6.0, 3.0), (11.0, 8.0), (6.0, 13.0)], line)],
        Icon::Up => vec![path(&[(8.0, 13.0), (8.0, 3.0)], line), path(&[(3.5, 7.5), (8.0, 3.0), (12.5, 7.5)], line)],
        Icon::Chevron => vec![path(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)], line)],
        Icon::Search => vec![ring(7.0, 7.0, 4.5), path(&[(10.5, 10.5), (14.0, 14.0)], line)],
        Icon::Plus => vec![path(&[(8.0, 3.0), (8.0, 13.0)], line), path(&[(3.0, 8.0), (13.0, 8.0)], line)],
        Icon::Compose => vec![
            rect(1.5, 3.0, 14.5, 13.0),
            path(&[(4.0, 6.0), (6.0, 8.0), (4.0, 10.0)], faint),
            path(&[(7.5, 10.0), (11.5, 10.0)], faint),
        ],
        Icon::Key => vec![ring(5.0, 8.0, 2.8), path(&[(7.8, 8.0), (14.0, 8.0)], line), path(&[(11.0, 8.0), (11.0, 10.5)], line), path(&[(13.5, 8.0), (13.5, 10.5)], line)],
        Icon::Terminal => vec![
            outline(&[(2.0, 3.5), (14.0, 3.5), (14.0, 12.0), (9.0, 12.0), (9.0, 13.5), (12.0, 13.5), (4.0, 13.5), (7.0, 13.5), (7.0, 12.0), (2.0, 12.0)], line),
            path(&[(4.5, 6.0), (6.5, 7.7), (4.5, 9.4)], faint),
            path(&[(8.0, 9.4), (11.5, 9.4)], faint),
        ],
        Icon::Transfer => {
            let teal = Stroke::new(1.5 * unit, crate::theme::TRANSFER_BAR);
            vec![
                path(&[(5.0, 13.5), (5.0, 3.0)], teal),
                path(&[(2.0, 6.0), (5.0, 3.0), (8.0, 6.0)], teal),
                path(&[(11.0, 2.5), (11.0, 13.0)], teal),
                path(&[(8.0, 10.0), (11.0, 13.0), (14.0, 10.0)], teal),
            ]
        },
        Icon::Tunnel => vec![
            ring(3.5, 8.0, 2.2),
            ring(12.5, 8.0, 2.2),
            path(&[(5.7, 6.8), (10.3, 6.8)], line),
            path(&[(10.3, 9.2), (5.7, 9.2)], line),
        ],
        Icon::Log => vec![
            ring(8.0, 8.0, 5.5),
            disc(8.0, 8.0, 2.6),
        ],
    };
    painter.extend(shapes);
}

/// A line along the part of a circle that goes from angle `from` to angle `to`.
fn arc(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = (((to - from).abs() / TAU * 32.0).ceil() as usize).max(2);
    (0..=steps)
        .map(|step| {
            let angle = from + (to - from) * step as f32 / steps as f32;
            pos2(center.x + radius * angle.cos(), center.y + radius * angle.sin())
        })
        .collect()
}
