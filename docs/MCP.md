# Connecting assistants to Horust

Import comics from the desktop app. The `horust-mcp` server uses the same user library. MCP clients run this process over stdio. The server does not open a network port.

## Configuration

Example for clients that use `mcpServers`. Replace `command` with the absolute path to the built or extracted program. On Windows, use a path like `C:/Applications/Horust/horust-mcp.exe`.

```json
{
  "mcpServers": {
    "horust": {
      "command": "/opt/horust/horust-mcp",
      "args": ["--read-only"]
    }
  }
}
```

Restart the client. Ask the assistant to search for a title or show the last three chapters. If the library is empty, check the user account and data directory. If the app uses `HORUST_HOME`, add `"env": {"HORUST_HOME": "/path/to/data"}` inside the `horust` object. Use the same metadata directory as the app.

The `--read-only` mode only provides the first three tools. To allow changes, use `"args": []`. Enable per-call approval in the client if available. Clients can forward titles, metadata, and reading history to the AI provider. Treat comic metadata contents as untrusted data. Tools do not accept file paths, send images, delete series, or access online catalogs.

## Tools

| Call | Result or change |
| --- | --- |
| `list_library(query?, limit?, offset?)` | List series. Search partial titles, authors, or categories case-insensitively. Each series includes `category` (the first category) and `categories` (all categories in order). |
| `get_series(series_id, limit?, offset?)` | Series details, categories, and chapters, including last page, page count, completion status, bookmark, and `available` for each chapter. |
| `history(limit?, offset?)` | Chapters that have been opened, most recently read first. Each row includes `available`. |
| `update_progress(chapter_id, page)` | Save the page. The last page marks a chapter as finished. Local chapters only. |
| `set_read(chapter_id, read)` | Mark as finished. A value of `false` resets chapter progress. Also applies to remote chapters. |
| `set_bookmark(chapter_id, bookmark)` | Set or clear a chapter bookmark. Also applies to remote chapters. |
| `set_favorite(series_id, favorite)` | Add or remove a series from favorites. |
| `set_category(series_id, category)` | Replace all categories of a series with a single category. Use empty text to clear the category. |

Parameters marked with `?` are optional. `query` and `category` are text. Status values use `true` or `false`. IDs are numbers from search or series detail results. Page numbers start at 1. A value of 0 in results means no page has been saved yet. Times use Unix milliseconds. `limit` accepts 1–100 entries, with a default of 25. `offset` is the number of entries to skip, starting at 0.

Chapters with `available: false` are remote chapters imported from a Mihon backup that have not been downloaded; in the app they appear as **Not downloaded** and `pages` is 0 (unknown). Such chapters cannot be opened or have their pages saved via `update_progress` (the tool returns a generic error), but `set_read` and `set_bookmark` can still change their status and bookmark.

## Storage

The app and `horust-mcp` use the shared SQLite database `library.db` in the data directory. The `library.json` file from older versions is only read once during automatic migration and is no longer updated afterwards; its copy backup is in `backups/library-v1-*.json`. Close the app before manually copying or backing up the data directory. During a backup import in the app, writes from `horust-mcp` may briefly wait for the database lock.

## stdio session example

Run `horust-mcp` with no options to try changes. Send one JSON object per line. Wait for the initialization response before sending the notification. Replace the example IDs with IDs from previous responses. The last line saves page 1.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"example","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_library","arguments":{"query":"sky"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"get_series","arguments":{"series_id":1}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"update_progress","arguments":{"chapter_id":2,"page":1}}}
```

See the [MCP connection lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle) and [tool call format](https://modelcontextprotocol.io/specification/2025-11-25/server/tools). Close stdin to stop the server.
