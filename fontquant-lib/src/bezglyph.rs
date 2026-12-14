use kurbo::{BezPath, Shape};
use linesweeper::{BinaryOp, FillRule, binary_op, topology::Contours};

use crate::error::FontquantError;

#[derive(Default, Debug, Clone)]
pub struct BezGlyph(pub(crate) Vec<BezPath>);

impl BezGlyph {
    pub fn bbox(&self) -> Option<kurbo::Rect> {
        self.0
            .iter()
            .map(|path| path.bounding_box())
            .reduce(|acc, bbox| acc.union(bbox))
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> &mut BezPath {
        self.0.push(BezPath::new());
        #[allow(clippy::unwrap_used)] // We just added it
        self.0.last_mut().unwrap()
    }
    pub fn current(&mut self) -> &mut BezPath {
        if self.0.is_empty() {
            self.0.push(BezPath::new());
        }
        #[allow(clippy::unwrap_used)] // We know it's not empty
        self.0.last_mut().unwrap()
    }

    pub fn iter(&self) -> impl Iterator<Item = &BezPath> {
        self.0.iter()
    }

    pub fn remove_overlaps(&self) -> Result<BezGlyph, FontquantError> {
        // Concatenate all the bezpaths into one
        let bigpath = self.iter().fold(BezPath::new(), |mut acc, path| {
            acc.extend(path.iter());
            acc
        });
        let result = binary_op(
            &bigpath,
            &BezPath::new(),
            FillRule::NonZero,
            BinaryOp::Union,
        )
        .map_err(|_| FontquantError::LinesweeperError)?;
        Ok(result.into())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[allow(dead_code)] // Used while debugging
    pub fn to_svg(&self) -> String {
        let bigpath = self.iter().fold(BezPath::new(), |mut acc, path| {
            acc.extend(path.iter());
            acc
        });
        bigpath.to_svg()
    }
}

impl From<Contours> for BezGlyph {
    fn from(contours: Contours) -> Self {
        BezGlyph(
            contours
                .contours()
                // linesweeper >= 0.4 outputs kurbo (CCW in y-up) winding;
                // reverse to preserve CW-outer (TrueType) winding expected by quantifiers.
                .map(|c| c.path.reverse_subpaths())
                .collect::<Vec<_>>(),
        )
    }
}

impl skrifa::outline::OutlinePen for BezGlyph {
    fn move_to(&mut self, x: f32, y: f32) {
        self.next().move_to((x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.current().line_to((x, y));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.current().quad_to((cx0, cy0), (x, y));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.current().curve_to((cx0, cy0), (cx1, cy1), (x, y));
    }

    fn close(&mut self) {
        self.current().close_path();
    }
}

pub struct ScalerPen<'a> {
    pub pen: &'a mut dyn skrifa::outline::OutlinePen,
    scale: f32,
}

impl ScalerPen<'_> {
    pub fn new(pen: &mut dyn skrifa::outline::OutlinePen, scale: f32) -> ScalerPen<'_> {
        ScalerPen { pen, scale }
    }
}

impl skrifa::outline::OutlinePen for ScalerPen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pen.move_to(x * self.scale, y * self.scale);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.pen.line_to(x * self.scale, y * self.scale);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.pen.quad_to(
            cx0 * self.scale,
            cy0 * self.scale,
            x * self.scale,
            y * self.scale,
        );
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.pen.curve_to(
            cx0 * self.scale,
            cy0 * self.scale,
            cx1 * self.scale,
            cy1 * self.scale,
            x * self.scale,
            y * self.scale,
        );
    }

    fn close(&mut self) {
        self.pen.close();
    }
}

// Yes, this is a horrible piece of code. But it should hopefully go away soon
// when kurbo gets native path operations support. However, it's also quite useful
// for easy visualization.
#[cfg(test)]
pub(crate) fn bezpaths_to_skpath<'a, I: IntoIterator<Item = &'a BezPath>>(
    bezpaths: I,
) -> skia_safe::Path {
    let mut path = skia_safe::PathBuilder::new();
    for pathel in bezpaths.into_iter().flatten() {
        match pathel {
            kurbo::PathEl::MoveTo(point) => path.move_to((point.x as i32, point.y as i32)),
            kurbo::PathEl::LineTo(point) => path.line_to((point.x as i32, point.y as i32)),
            kurbo::PathEl::QuadTo(point, point1) => path.quad_to(
                (point.x as i32, point.y as i32),
                (point1.x as i32, point1.y as i32),
            ),
            kurbo::PathEl::CurveTo(point, point1, point2) => path.cubic_to(
                (point.x as i32, point.y as i32),
                (point1.x as i32, point1.y as i32),
                (point2.x as i32, point2.y as i32),
            ),
            kurbo::PathEl::ClosePath => path.close(),
        };
    }
    path.detach()
}

#[cfg(test)]
#[allow(dead_code)] // Used in tests
pub(crate) fn skpath_to_bezglyph(path: skia_safe::Path) -> BezGlyph {
    let points = path.points();
    let verbs = path.verbs();
    let mut newglyph = BezGlyph::default();
    let mut cur_pt = 0;
    for verb in verbs {
        match verb {
            skia_safe::PathVerb::Move => {
                <BezGlyph as skrifa::outline::OutlinePen>::move_to(
                    &mut newglyph,
                    points[cur_pt].x,
                    points[cur_pt].y,
                );
                cur_pt += 1;
            }
            skia_safe::PathVerb::Line => {
                <BezGlyph as skrifa::outline::OutlinePen>::line_to(
                    &mut newglyph,
                    points[cur_pt].x,
                    points[cur_pt].y,
                );
                cur_pt += 1;
            }
            skia_safe::PathVerb::Quad => {
                <BezGlyph as skrifa::outline::OutlinePen>::quad_to(
                    &mut newglyph,
                    points[cur_pt].x,
                    points[cur_pt].y,
                    points[cur_pt + 1].x,
                    points[cur_pt + 1].y,
                );
                cur_pt += 2;
            }
            skia_safe::PathVerb::Conic => {
                panic!("You got a conic curve into a TrueType font, clever you.")
            }
            skia_safe::PathVerb::Cubic => {
                <BezGlyph as skrifa::outline::OutlinePen>::curve_to(
                    &mut newglyph,
                    points[cur_pt].x,
                    points[cur_pt].y,
                    points[cur_pt + 1].x,
                    points[cur_pt + 1].y,
                    points[cur_pt + 2].x,
                    points[cur_pt + 2].y,
                );
                cur_pt += 3;
            }
            skia_safe::PathVerb::Close => {
                <BezGlyph as skrifa::outline::OutlinePen>::close(&mut newglyph);
            }
        }
    }
    newglyph
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_overlaps_outputs_cw_outer_and_ccw_inner_winding() -> Result<(), FontquantError> {
        let rect_path = |x0: f64, y0: f64, x1: f64, y1: f64, cw_y_up: bool| {
            let mut path = BezPath::new();
            path.move_to((x0, y0));
            if cw_y_up {
                path.line_to((x0, y1));
                path.line_to((x1, y1));
                path.line_to((x1, y0));
            } else {
                path.line_to((x1, y0));
                path.line_to((x1, y1));
                path.line_to((x0, y1));
            }
            path.close_path();
            path
        };

        // In y-up font coordinates, kurbo::Shape::area() is negative for CW
        // (TrueType outer) and positive for CCW (TrueType counter/hole).
        for input_outer_cw in [true, false] {
            let outer = rect_path(0.0, 0.0, 100.0, 100.0, input_outer_cw);
            let inner = rect_path(25.0, 25.0, 75.0, 75.0, !input_outer_cw);
            let glyph = BezGlyph(vec![outer, inner]);

            let result = glyph.remove_overlaps()?;
            assert_eq!(result.0.len(), 2);

            let mut areas: Vec<f64> = result.iter().map(|p| p.area()).collect();
            areas.sort_by(|a, b| a.total_cmp(b));

            // Larger-magnitude contour is the outer square (CW in y-up => negative area).
            assert!(
                (areas[0] - (-10_000.0)).abs() < 1e-3,
                "expected CW outer contour with area -10000, got {}",
                areas[0]
            );
            // Smaller-magnitude contour is the inner counter (CCW in y-up => positive area).
            assert!(
                (areas[1] - 2_500.0).abs() < 1e-3,
                "expected CCW inner contour with area +2500, got {}",
                areas[1]
            );
        }
        Ok(())
    }
}
