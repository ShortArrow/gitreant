import type { Meta, StoryObj } from "@storybook/react-vite";
import { RepoCard } from "../RepoCard";
import { SettingsContext } from "../settings";
import {
  avatarRepo,
  commitDetail,
  erroredRepo,
  fileDiff,
  linearRepo,
  longMergeRepo,
  mergeRepo,
  stashRepo,
  submoduleGraphs,
  uncommittedRepo,
} from "./mock";

const meta: Meta<typeof RepoCard> = {
  title: "Pane/RepoCard",
  component: RepoCard,
  parameters: { layout: "padded" },
  // Clicking a commit row opens the detail panel with this mock; clicking a
  // file (or "Diff all") in it opens the diff pane. Resting on a row shows
  // the mock's body.
  args: {
    loadDetail: async () => commitDetail,
    loadBody: async () => commitDetail.message.split("\n\n").slice(1).join("\n\n"),
    loadDiff: async () => fileDiff,
    loadCommitDiff: async () => [fileDiff],
    loadPrs: async () => ({ prs: [], merged: [] }),
    loadSubmodules: async () => [],
  },
};
export default meta;

type Story = StoryObj<typeof RepoCard>;

export const MergeHistory: Story = {
  args: { repo: mergeRepo },
};

export const LongSpanMerge: Story = {
  args: { repo: longMergeRepo },
};

export const Linear: Story = {
  args: { repo: linearRepo },
};

/** A dirty working tree: the uncommitted changes sit above HEAD as a row
 * of their own, hollow-dashed in the graph. */
export const UncommittedChanges: Story = {
  args: { repo: uncommittedRepo },
};

/** A stash with the internals toggle off: it folds down to a single node. */
export const StashCollapsed: Story = {
  args: { repo: stashRepo },
};

/** The same stash with the internals revealed: dashed links fan out to the
 * index and untracked-files helper commits. */
export const StashInternals: Story = {
  args: { repo: stashRepo },
  decorators: [
    (Story) => (
      <SettingsContext.Provider
        value={{
          buttonStyle: "icon-label",
          lang: "en",
          dateFormat: "iso",
          squashLinks: true,
          thickness: true,
          thicknessOutline: false,
          lineCounts: "numbers",
          weekStart: "monday",
          stashInternals: true,
          avatars: true,
          submoduleLinks: true,
          vimKeys: false,
        }}
      >
        <Story />
      </SettingsContext.Provider>
    ),
  ],
};

/** Commit rows with GitHub author avatars resolved by the server. */
export const Avatars: Story = {
  args: { repo: avatarRepo },
};

/** A submodule graph in its own region left of the main graph, with dashed
 * links to the superproject commits that moved its pointer (item 9). */
export const SubmoduleCorrelation: Story = {
  args: {
    repo: mergeRepo,
    loadSubmodules: async () => submoduleGraphs,
  },
};

export const ReadError: Story = {
  args: { repo: erroredRepo },
};
