-- Storage limitation: records when automatic classroom retention was introduced.
-- No classroom is deleted automatically sooner than the warning period after
-- this moment, so existing installations always see a warning first.
CREATE TABLE data_lifecycle (
 id INTEGER PRIMARY KEY CHECK(id = 1),
 retention_since INTEGER NOT NULL DEFAULT (unixepoch())
);
INSERT INTO data_lifecycle(id) VALUES(1);
