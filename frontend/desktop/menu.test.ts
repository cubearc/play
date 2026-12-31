import assert from "node:assert/strict";
import test from "node:test";
import { menuTemplate } from "./menu.ts";

test("desktop menus offer an explicit Quit action even when the last window stays open", () => {
  const actions = {
    newWindow() {},
    copyLink() {},
    disconnect() {},
    openFolder() {},
  };
  for (const platform of ["linux", "win32", "darwin"] as const) {
    const menu = menuTemplate(platform, actions);
    const file = menu.find((item) => item.label === "File");
    assert.ok(Array.isArray(file?.submenu));
    assert.equal(
      file.submenu.some((item) => item.click === actions.disconnect),
      platform !== "win32",
      `${platform}: only show disconnect for supported external sessions`,
    );
    if (platform === "darwin")
      assert.ok(menu.some((item) => item.role === "appMenu"));
    else {
      assert.ok(
        file.submenu.some((item) => item.role === "quit"),
        `${platform}: File must offer Quit`,
      );
    }
  }
});
