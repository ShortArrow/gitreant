import { test, expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";

interface IndexEntry {
  id: string;
  title: string;
  name: string;
  type: string;
}

const index: { entries: Record<string, IndexEntry> } = JSON.parse(
  readFileSync(new URL("../storybook-static/index.json", import.meta.url), "utf8"),
);
const stories = Object.values(index.entries).filter(
  (entry) => entry.type === "story",
);

/** A transparent 1×1 PNG, served in place of every image from another host. */
const blankPng = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=",
  "base64",
);

/** Console errors, uncaught exceptions and /api requests the page makes.
 *  Requests to other hosts (the mock avatars) never leave the machine. */
async function watch(page: Page) {
  await page.route(
    (url) => url.hostname !== "127.0.0.1",
    (route) =>
      route.fulfill({ status: 200, contentType: "image/png", body: blankPng }),
  );
  const errors: string[] = [];
  const apiRequests: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(message.text());
  });
  page.on("pageerror", (error) => errors.push(String(error)));
  page.on("request", (request) => {
    if (new URL(request.url()).pathname.startsWith("/api/")) {
      apiRequests.push(request.url());
    }
  });
  return { errors, apiRequests };
}

test("RepoCard's controls list its props", async ({ page }) => {
  const seen = await watch(page);
  await page.goto("/?path=/story/pane-repocard--linear");

  const propNames = page.locator(
    "#storybook-panel-root .docblock-argstable tbody tr td:first-child",
  );
  await expect(propNames.filter({ hasText: /^repo\b/ })).toHaveCount(1);
  await expect(propNames.filter({ hasText: /^onOpenSubmodule\b/ })).toHaveCount(
    1,
  );
  expect(seen.errors).toEqual([]);
});

for (const story of stories) {
  test(`${story.title} / ${story.name} renders without errors or /api calls`, async ({
    page,
  }) => {
    const seen = await watch(page);
    await page.goto(`/iframe.html?id=${story.id}&viewMode=story`);

    await expect(page.locator("body.sb-show-main")).toHaveCount(1);
    await page.waitForLoadState("networkidle");
    expect(seen.errors).toEqual([]);
    expect(seen.apiRequests).toEqual([]);
  });
}
