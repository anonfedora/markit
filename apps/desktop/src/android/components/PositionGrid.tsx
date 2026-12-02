// 9 fixed anchor points. Fractions derived from tokens.json's
// `defaults.edgeMarginPercentOfWidth` (5%): edge cells sit at 0.05/0.95,
// the middle row/column at 0.5 — the same (x, y) fractions `Placement`
// already uses for free-drag placement on desktop.
const MARGIN = 0.05;
const MID = 0.5;
const AXIS = [MARGIN, MID, 1 - MARGIN];

export function anchorToXY(row: number, col: number): { x: number; y: number } {
  return { x: AXIS[col], y: AXIS[row] };
}

// Nearest anchor cell for an arbitrary (x, y) — used to reflect a value
// loaded from settings (which may not land exactly on a grid point, e.g.
// from a pre-existing desktop-style placement) as a selected cell.
function nearestCell(x: number, y: number): { row: number; col: number } {
  const nearest = (v: number) => AXIS.reduce((best, cur, i) => (Math.abs(cur - v) < Math.abs(AXIS[best] - v) ? i : best), 0);
  return { row: nearest(y), col: nearest(x) };
}

export function PositionGrid({
  x,
  y,
  onChange,
}: {
  x: number;
  y: number;
  onChange: (xy: { x: number; y: number }) => void;
}) {
  const selected = nearestCell(x, y);
  return (
    <div className="position-grid" role="group" aria-label="Watermark position">
      {[0, 1, 2].map((row) =>
        [0, 1, 2].map((col) => {
          const isSelected = selected.row === row && selected.col === col;
          return (
            <button
              key={`${row}-${col}`}
              className="position-cell"
              aria-pressed={isSelected}
              aria-label={`Position ${row * 3 + col + 1} of 9`}
              onClick={() => onChange(anchorToXY(row, col))}
            >
              <span className="position-cell-dot" />
            </button>
          );
        }),
      )}
    </div>
  );
}
