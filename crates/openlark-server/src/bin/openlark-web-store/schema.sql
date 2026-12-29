CREATE TABLE IF NOT EXISTS ol_web_spaces (
  space_id BINARY(32) NOT NULL,
  revision BIGINT UNSIGNED NOT NULL,
  sealed_snapshot LONGBLOB NOT NULL,
  updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
  PRIMARY KEY (space_id)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS ol_web_files (
  space_id BINARY(32) NOT NULL,
  file_id BINARY(16) NOT NULL,
  sealed_name VARBINARY(1024) NOT NULL,
  byte_size BIGINT UNSIGNED NOT NULL,
  created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
  PRIMARY KEY (space_id, file_id),
  KEY recent (space_id, created_at)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS ol_web_feedback (
  space_id BINARY(32) NOT NULL,
  request_id BINARY(16) NOT NULL,
  sealed_body BLOB NOT NULL,
  created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
  PRIMARY KEY (space_id, request_id),
  KEY by_account (space_id, created_at),
  KEY recent (created_at)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS ol_web_chunks (
  space_id BINARY(32) NOT NULL,
  part INT UNSIGNED NOT NULL,
  payload MEDIUMBLOB NOT NULL,
  PRIMARY KEY(space_id,part)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS ol_web_links (
  space_id BINARY(32) NOT NULL,
  doc_id BIGINT UNSIGNED NOT NULL,
  digest BINARY(32) NOT NULL,
  expires BIGINT UNSIGNED NOT NULL,
  editable BOOLEAN NOT NULL,
  pass_hash VARBINARY(32),
  failures INT UNSIGNED NOT NULL DEFAULT 0,
  retry_after BIGINT UNSIGNED NOT NULL DEFAULT 0,
  PRIMARY KEY(space_id,doc_id),
  UNIQUE KEY link_token(digest)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS ol_web_daily (
  day DATE NOT NULL,
  actor BINARY(32) NOT NULL,
  client TINYINT UNSIGNED NOT NULL,
  opens BIGINT UNSIGNED NOT NULL DEFAULT 0,
  saves BIGINT UNSIGNED NOT NULL DEFAULT 0,
  uploads BIGINT UNSIGNED NOT NULL DEFAULT 0,
  downloads BIGINT UNSIGNED NOT NULL DEFAULT 0,
  PRIMARY KEY (day,actor,client)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS ol_web_deliveries (
  space_id BINARY(32) NOT NULL,
  delivery_id BINARY(16) NOT NULL,
  digest BINARY(32) NOT NULL,
  expires BIGINT UNSIGNED NOT NULL,
  visits BIGINT UNSIGNED NOT NULL DEFAULT 0,
  sealed_summary BLOB NOT NULL,
  sealed_body MEDIUMBLOB NOT NULL,
  body_size BIGINT UNSIGNED NOT NULL,
  updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
  PRIMARY KEY (space_id, delivery_id),
  UNIQUE KEY delivery_grant (digest)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS ol_web_agent_grants (
  digest BINARY(32) NOT NULL,
  space_id BINARY(32) NOT NULL,
  grant_id CHAR(32) NOT NULL,
  workspace_id BIGINT UNSIGNED NOT NULL,
  expires BIGINT UNSIGNED NOT NULL,
  sealed_body MEDIUMBLOB NOT NULL,
  serial BIGINT UNSIGNED NOT NULL DEFAULT 1,
  PRIMARY KEY (digest),
  UNIQUE KEY agent_id (space_id, grant_id),
  KEY agent_list (space_id, workspace_id, expires)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS ol_web_team_memberships (
  id CHAR(36) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
  owner_id BINARY(32) NOT NULL,
  member_id BINARY(32) NOT NULL,
  workspace BIGINT UNSIGNED NOT NULL,
  generation BIGINT UNSIGNED NOT NULL,
  sealed_record MEDIUMBLOB NOT NULL,
  updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
  PRIMARY KEY (id),
  UNIQUE KEY team_person (owner_id, workspace, member_id),
  KEY team_inbox (member_id, updated_at)
) ENGINE=InnoDB;
