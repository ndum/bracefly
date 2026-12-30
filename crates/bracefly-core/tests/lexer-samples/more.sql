-- The tides of a harbor
/* A block
   comment */
CREATE TABLE IF NOT EXISTS tides (
    id BIGSERIAL PRIMARY KEY, harbor_id INT NOT NULL REFERENCES harbors(id) ON DELETE CASCADE,
    height NUMERIC(5, 2) DEFAULT 3.5 CHECK (height > 0), name VARCHAR(80) UNIQUE, "Quoted" TEXT, at TIMESTAMP WITH TIME ZONE
);
WITH RECURSIVE high AS (SELECT t.*, ROW_NUMBER() OVER (PARTITION BY t.harbor_id ORDER BY t.height DESC) AS place FROM tides AS t)
SELECT h.name, COUNT(DISTINCT t.id) AS "count", COALESCE(MAX(t.height), 0x1F) AS highest, 'it''s' || E'\n' AS text
FROM harbors h LEFT OUTER JOIN tides t ON t.harbor_id = h.id AND t.height BETWEEN 1 AND 1e3
WHERE h.name LIKE 'H%' AND h.id IN (1, 2) OR NOT EXISTS (SELECT 1 FROM high) AND h.x IS NOT NULL
GROUP BY h.name HAVING COUNT(*) > 3 ORDER BY 2 DESC NULLS LAST LIMIT 10 OFFSET :days;
INSERT INTO `tides` (id, [name]) VALUES (1, NULL), (2, TRUE) ON CONFLICT DO NOTHING RETURNING id;
UPDATE tides SET height = height + 1, name = @name WHERE id = $1; BEGIN; COMMIT;
CREATE OR REPLACE FUNCTION rise(days INTEGER) RETURNS void AS $$ BEGIN RETURN; END; $$ LANGUAGE plpgsql;
CASE WHEN a <> b THEN 1 ELSE 2 END; CREATE INDEX i ON tides USING btree (name); DROP VIEW v;
