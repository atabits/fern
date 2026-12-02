import fern from "fern";
import {
  Badge,
  Button,
  Card,
  Checkbox,
  Divider,
  HStack,
  Markdown,
  Scroll,
  Spacer,
  Text,
  TextArea,
  VStack,
  openModalView,
  useEffect,
  useRef,
  useState,
} from "@fern/sdk";
import type { GitHubClient } from "../github_api.ts";
import { formatRelativeTime, truncateText } from "../markdown.ts";
import { readSettings } from "../settings.ts";
import type { GitHubSyncEngine } from "../sync.ts";
import type { GitHubComment, GitHubWorkItem } from "../types.ts";

const MAX_COMMENT_PREVIEW_CHARS = 2_000;

export interface CommentModalDeps {
  client: GitHubClient;
  syncEngine: GitHubSyncEngine;
}

interface CommentsLoadState {
  loaded: boolean;
  loading: boolean;
  items: GitHubComment[];
  error: string | null;
}

interface SubmitState {
  submitting: boolean;
  error: string | null;
}

export function openQuickCommentModal(
  item: GitHubWorkItem,
  deps: CommentModalDeps,
): void {
  const modalTitle = `Comment on ${item.repo}#${item.number}`;

  openModalView(modalTitle, ({ close }) => {
    const mountedRef = useRef(true);
    // Keep comment draft purely in a ref so typing in `<TextArea>` NEVER calls `setState`
    // (which would push a new `OpenModal` tree, bump `modal_generation`, and steal GPUI focus).
    const draftRef = useRef("");
    const [closeAfter, setCloseAfter] = useState(false);
    const [submitState, setSubmitState] = useState<SubmitState>({
      submitting: false,
      error: null,
    });
    const [commentsState, setCommentsState] = useState<CommentsLoadState>({
      loaded: false,
      loading: false,
      items: [],
      error: null,
    });

    useEffect(() => {
      mountedRef.current = true;
      return () => {
        mountedRef.current = false;
      };
    }, []);

    async function handleLoadComments(): Promise<void> {
      if (commentsState.loading) return;
      setCommentsState({
        loaded: commentsState.loaded,
        loading: true,
        items: commentsState.items,
        error: null,
      });
      try {
        const settings = readSettings(fern);
        const loaded = await deps.client.fetchComments(
          settings,
          item.owner,
          item.repoName,
          item.number,
        );
        if (!mountedRef.current) return;
        setCommentsState({
          loaded: true,
          loading: false,
          items: loaded.slice(-5),
          error: null,
        });
      } catch (err) {
        if (!mountedRef.current) return;
        const msg = err instanceof Error ? err.message : String(err);
        setCommentsState({
          loaded: true,
          loading: false,
          items: [],
          error: msg,
        });
      }
    }

    async function handleSubmit(): Promise<void> {
      if (submitState.submitting) {
        return;
      }
      const body = draftRef.current.trim();
      if (!body) {
        fern.ui.toast("Write a comment before posting.", "warning");
        return;
      }
      setSubmitState({ submitting: true, error: null });
      try {
        await deps.syncEngine.postCommentAndMaybeClose(
          item,
          body,
          item.kind === "issue" && item.state === "open" && closeAfter,
        );
        if (!mountedRef.current) return;
        draftRef.current = "";
        close();
      } catch (err) {
        if (!mountedRef.current) return;
        const msg = err instanceof Error ? err.message : String(err);
        setSubmitState({ submitting: false, error: msg });
      }
    }

    return (
      <VStack gap={12} padding={4}>
        <HStack align="center" gap={8} wrap>
          <Badge color="accent">
            {item.kind === "pr" ? "PR" : "Issue"} #{item.number}
          </Badge>
          <Text weight="semibold" size="sm">
            {item.title}
          </Text>
          <Spacer />
          {item.commentsCount > 0 && !commentsState.loaded ? (
            <Button
              label={`Show recent (${item.commentsCount})`}
              variant="ghost"
              size="sm"
              icon="eye"
              loading={commentsState.loading}
              onClick={() => handleLoadComments()}
            />
          ) : null}
        </HStack>

        {commentsState.error ? (
          <Text color="warning" size="xs">
            Could not load comments: {commentsState.error}
          </Text>
        ) : null}

        {commentsState.loaded && commentsState.items.length > 0 ? (
          <>
            <Text muted size="xs" weight="semibold">
              Recent comments ({commentsState.items.length})
            </Text>
            <Scroll key="gh-comment-history-scroll" maxHeight={180}>
              {commentsState.items.map((c) => (
                <Card key={`gh-comment-${c.id}`} padding={10}>
                  <HStack justify="between" align="center">
                    <Text weight="semibold" size="xs">
                      @{c.author}
                    </Text>
                    <Text muted size="xs">
                      {formatRelativeTime(c.createdAt)}
                    </Text>
                  </HStack>
                  <Markdown
                    content={
                      c.body
                        ? truncateText(c.body, MAX_COMMENT_PREVIEW_CHARS)
                        : "_Empty comment_"
                    }
                  />
                </Card>
              ))}
            </Scroll>
            <Divider />
          </>
        ) : commentsState.loaded ? (
          <Text muted size="xs">
            No comments yet.
          </Text>
        ) : null}

        <Text size="sm" weight="medium">
          New Comment (Markdown)
        </Text>
        <TextArea
          key="gh-quick-comment-textarea"
          value={draftRef.current}
          revision={1}
          rows={5}
          placeholder="Write a comment in Markdown..."
          disabled={submitState.submitting}
          onChange={(val) => {
            draftRef.current = val;
          }}
        />

        {item.kind === "issue" && item.state === "open" ? (
          <Checkbox
            key="gh-comment-close-issue"
            checked={closeAfter}
            disabled={submitState.submitting}
            label="Close this issue on GitHub after commenting"
            onChange={(checked) => setCloseAfter(checked)}
          />
        ) : null}

        {submitState.error ? (
          <Text color="error" size="sm">
            {submitState.error}
          </Text>
        ) : null}

        <HStack justify="end" gap={8}>
          <Button
            label="Cancel"
            variant="secondary"
            size="sm"
            disabled={submitState.submitting}
            onClick={() => close()}
          />
          <Button
            label={closeAfter ? "Comment & Close" : "Post Comment"}
            variant="primary"
            size="sm"
            icon="check"
            loading={submitState.submitting}
            disabled={submitState.submitting}
            onClick={() => handleSubmit()}
          />
        </HStack>
      </VStack>
    );
  });
}
