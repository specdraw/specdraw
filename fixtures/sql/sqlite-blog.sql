-- SQLite Publishing & Tagging Schema (Golden SQL Fixture)
-- Demonstrates: PRAGMA, AUTOINCREMENT, bracket quoting, inline REFERENCES,
-- nullable self-referencing FK, composite-PK M:N join table, and STRICT tables.

PRAGMA foreign_keys = ON;

CREATE TABLE [authors] (
  [id] INTEGER PRIMARY KEY AUTOINCREMENT,
  [handle] TEXT NOT NULL UNIQUE,
  [display_name] TEXT NOT NULL
) STRICT;

CREATE TABLE [posts] (
  [id] INTEGER PRIMARY KEY AUTOINCREMENT,
  [author_id] INTEGER NOT NULL REFERENCES [authors]([id]) ON DELETE CASCADE,
  [slug] TEXT NOT NULL UNIQUE,
  [title] TEXT NOT NULL,
  [published_at] TEXT
) STRICT;

CREATE TABLE [comments] (
  [id] INTEGER PRIMARY KEY AUTOINCREMENT,
  [post_id] INTEGER NOT NULL REFERENCES [posts]([id]) ON DELETE CASCADE,
  [author_id] INTEGER REFERENCES [authors]([id]) ON DELETE SET NULL,
  [body] TEXT NOT NULL
) STRICT;

CREATE TABLE [tags] (
  [id] INTEGER PRIMARY KEY AUTOINCREMENT,
  [name] TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE [post_tags] (
  [post_id] INTEGER NOT NULL REFERENCES [posts]([id]) ON DELETE CASCADE,
  [tag_id] INTEGER NOT NULL REFERENCES [tags]([id]) ON DELETE CASCADE,
  PRIMARY KEY ([post_id], [tag_id])
) STRICT;
