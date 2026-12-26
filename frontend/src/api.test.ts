import { afterEach, beforeEach, expect, test, vi } from "vitest";
import {
  fetchCommitBody,
  fetchFileContent,
  fetchFileDiff,
  fetchRepoView,
} from "./api";

const fetchMock =
  vi.fn<(url: string, init: RequestInit) => Promise<Response>>();

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

test("a refused file diff says what the server said, else its status", async () => {
  fetchMock.mockResolvedValueOnce(
    new Response("no such path", { status: 400 }),
  );
  await expect(fetchFileDiff("r", "c", "p")).rejects.toThrow("no such path");
  fetchMock.mockResolvedValueOnce(new Response("", { status: 500 }));
  await expect(fetchFileDiff("r", "c", "p")).rejects.toThrow(
    "file diff failed: 500",
  );
});

test("fetchFileContent reads a missing or null text as null", async () => {
  fetchMock.mockResolvedValueOnce(
    new Response(JSON.stringify({ text: "a\n" })),
  );
  expect(await fetchFileContent("r", "c", "p")).toBe("a\n");
  fetchMock.mockResolvedValueOnce(new Response(JSON.stringify({ text: null })));
  expect(await fetchFileContent("r", "c", "p")).toBeNull();
  fetchMock.mockResolvedValueOnce(new Response(JSON.stringify({})));
  expect(await fetchFileContent("r", "c", "p")).toBeNull();
});

test("fetchRepoView asks for a paged prefix only when given a limit", async () => {
  fetchMock.mockImplementation(async () => new Response("{}"));
  await fetchRepoView("r", 50);
  expect(JSON.parse(fetchMock.mock.calls[0][1].body as string)).toEqual({
    repo: "r",
    limit: 50,
  });
  await fetchRepoView("r");
  expect(JSON.parse(fetchMock.mock.calls[1][1].body as string)).toEqual({
    repo: "r",
  });
});

test("fetchCommitBody returns the body text", async () => {
  fetchMock.mockResolvedValueOnce(
    new Response(JSON.stringify({ body: "Why." })),
  );
  expect(await fetchCommitBody("r", "c")).toBe("Why.");
});
