// Moving between a grid's cells from the keyboard, as a spreadsheet does: Tab
// goes to the next cell to the right, and Enter to the next cell below.

/** Which way a key moves the focus. */
export type GridMove = "right" | "left" | "down" | "up";

/** What a keystroke in a cell's control asks for, or null where the key is
 *  the control's own. Tab and Shift+Tab move right and left from any control;
 *  Enter and Shift+Enter move down and up from a box of one line or a select,
 *  but not from a box of several lines, where Enter breaks the line, nor from
 *  a button, which Enter presses. A key held with Ctrl, Alt or Meta is left
 *  alone, as is one a control has already handled. */
export function gridMove(key: {
  key: string;
  shiftKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  defaultPrevented: boolean;
  /** The tag of the focused control, lower case. */
  tag: string;
}): GridMove | null {
  if (key.defaultPrevented || key.ctrlKey || key.altKey || key.metaKey) return null;
  if (key.key === "Tab") return key.shiftKey ? "left" : "right";
  if (key.key === "Enter" && (key.tag === "input" || key.tag === "select")) {
    return key.shiftKey ? "up" : "down";
  }
  return null;
}

/** The cells a move goes between: how many rows and columns there are, and
 *  whether a cell can be focused, which is asked only of the cells a move
 *  passes. */
export interface Grid {
  rows: number;
  columns: number;
  editable: (row: number, column: number) => boolean;
}

/** The cell a move lands on, as [row, column], or null where there is none.
 *  Right and left read the grid row by row, so the last cell of a row goes on
 *  to the first of the next; down and up keep the column. Cells that cannot be
 *  focused are passed over. */
export function gridTarget(
  grid: Grid,
  row: number,
  column: number,
  move: GridMove,
): [number, number] | null {
  if (move === "down" || move === "up") {
    const step = move === "down" ? 1 : -1;
    for (let r = row + step; r >= 0 && r < grid.rows; r += step) {
      if (grid.editable(r, column)) return [r, column];
    }
    return null;
  }
  const step = move === "right" ? 1 : -1;
  let r = row;
  let c = column + step;
  while (r >= 0 && r < grid.rows) {
    while (c >= 0 && c < grid.columns) {
      if (grid.editable(r, c)) return [r, c];
      c += step;
    }
    r += step;
    c = step === 1 ? 0 : grid.columns - 1;
  }
  return null;
}
