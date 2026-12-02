//! 把數值序列轉成 Slint 長條圖資料（比例＋Y 軸刻度文字）。

use slint::{ModelRc, SharedString, VecModel};
use what_core::Source;

use crate::ChartBar;

/// 每個來源一個堆疊系列，順序同 [`Source::ALL`]。
pub type Series = [f64; Source::ALL.len()];

/// 一根長條的原始數值。
pub struct Point {
    pub label: String,
    pub values: Series,
    pub tip: String,
}

pub struct ChartData {
    pub bars: ModelRc<ChartBar>,
    pub y_labels: ModelRc<SharedString>,
}

/// 只有單一來源有值的系列。
pub fn single(source: Source, value: f64) -> Series {
    let mut values = [0.0; Source::ALL.len()];
    values[source.index()] = value;
    values
}

/// 取「好看」的上限：1、2、2.5、5 × 10^n。
pub fn nice_ceiling(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return 1.0;
    }
    let exp = value.log10().floor();
    let base = 10f64.powf(exp);
    for step in [1.0, 2.0, 2.5, 5.0, 10.0] {
        let candidate = step * base;
        if candidate >= value * 0.999_999 {
            return candidate;
        }
    }
    10.0 * base
}

/// 建立圖表資料；`fmt` 用於 Y 軸刻度文字。Y 軸固定 5 條格線（上限、3/4、1/2、1/4、0）。
pub fn build(points: Vec<Point>, fmt: impl Fn(f64) -> String) -> ChartData {
    let max = points
        .iter()
        .map(|p| p.values.iter().sum::<f64>())
        .fold(0.0, f64::max);
    if points.is_empty() {
        return ChartData {
            bars: ModelRc::new(VecModel::from(Vec::<ChartBar>::new())),
            y_labels: ModelRc::new(VecModel::from(Vec::<SharedString>::new())),
        };
    }
    let top = nice_ceiling(max);
    let bars: Vec<ChartBar> = points
        .into_iter()
        .map(|p| {
            let [a, b, c] = p.values.map(|v| (v / top) as f32);
            ChartBar {
                label: p.label.into(),
                a,
                b,
                c,
                tip: p.tip.into(),
            }
        })
        .collect();
    let y_labels: Vec<SharedString> = (0..=4)
        .map(|i| fmt(top * f64::from(4 - i) / 4.0).into())
        .collect();
    ChartData {
        bars: ModelRc::new(VecModel::from(bars)),
        y_labels: ModelRc::new(VecModel::from(y_labels)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_ceiling_steps() {
        assert_eq!(nice_ceiling(0.0), 1.0);
        assert_eq!(nice_ceiling(0.7), 1.0);
        assert_eq!(nice_ceiling(1.0), 1.0);
        assert_eq!(nice_ceiling(1.3), 2.0);
        assert_eq!(nice_ceiling(21.0), 25.0);
        assert_eq!(nice_ceiling(43.1), 50.0);
        assert_eq!(nice_ceiling(132_217_976.0), 200_000_000.0);
    }

    #[test]
    fn single_places_value_by_source() {
        assert_eq!(single(Source::Antigravity, 2.0), [0.0, 0.0, 2.0]);
    }
}
