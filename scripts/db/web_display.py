"""Rebuild display fields from verified store titles and Xiaoheihe API names."""
def initialize(db):
    db.execute("""CREATE TABLE IF NOT EXISTS web_display_titles (
        pcgw_id INTEGER NOT NULL, source TEXT NOT NULL, locale TEXT NOT NULL,
        title TEXT NOT NULL, url TEXT NOT NULL, observed_at TEXT NOT NULL,
        digest TEXT NOT NULL, PRIMARY KEY(pcgw_id,source,locale))""")
    db.execute("""CREATE TABLE IF NOT EXISTS catalog_original_titles (
        pcgw_id INTEGER PRIMARY KEY, title TEXT NOT NULL, revision INTEGER NOT NULL,
        evidence_source TEXT NOT NULL, digest TEXT NOT NULL)""")
    db.execute("""CREATE TABLE IF NOT EXISTS steam_identity_corrections (
        pcgw_id INTEGER NOT NULL, rejected_appid INTEGER NOT NULL, correct_appid INTEGER NOT NULL,
        evidence TEXT NOT NULL, PRIMARY KEY(pcgw_id,rejected_appid))""")
    # Only replace an independently disproved ID. A future previously unseen ID can still be reviewed.
    for operation, event in (('insert','INSERT'),('update','UPDATE OF steam_appid')):
        db.execute(f"""CREATE TRIGGER IF NOT EXISTS verified_steam_id_{operation} AFTER {event} ON games
            WHEN EXISTS (SELECT 1 FROM steam_identity_corrections
                         WHERE pcgw_id=NEW.pcgw_id AND rejected_appid=NEW.steam_appid)
            BEGIN UPDATE games SET steam_appid=(SELECT correct_appid FROM steam_identity_corrections
                WHERE pcgw_id=NEW.pcgw_id AND rejected_appid=NEW.steam_appid) WHERE pcgw_id=NEW.pcgw_id; END""")
    # Old importers may still refresh their source tables. A change to a live
    # name must match a recorded product page, including its exact punctuation.
    db.execute("DROP VIEW IF EXISTS preferred_web_titles")
    db.execute("""CREATE VIEW preferred_web_titles AS
        SELECT pcgw_id,locale,title FROM (
            SELECT *,row_number() OVER (PARTITION BY pcgw_id,locale ORDER BY
                fallback, CASE source WHEN 'xhh_api' THEN 0 WHEN 'steam' THEN 2
                WHEN 'steam_api' THEN 3 WHEN 'official' THEN 4 WHEN 'gog' THEN 5 WHEN 'epic' THEN 6 ELSE 7 END) AS rank FROM (
                SELECT pcgw_id,locale,title,source,0 AS fallback FROM web_display_titles
                WHERE source IN ('steam','official','gog','epic','xbox')
                   OR (source='steam_api' AND locale IN ('english','schinese','tchinese'))
                   OR (source='xhh_api' AND locale='schinese')
                UNION ALL
                SELECT pcgw_id,lang,title,source,CASE locale WHEN 'original' THEN 1 ELSE 2 END FROM web_display_titles
                CROSS JOIN (SELECT 'schinese' AS lang UNION ALL SELECT 'tchinese')
                WHERE (locale IN ('original','english') AND source IN ('steam','official','gog','epic','xbox'))
                   OR (locale='english' AND source='steam_api')
                UNION ALL
                SELECT pcgw_id,'english',title,source,1 FROM web_display_titles
                WHERE locale='original' AND source IN ('steam','official','gog','epic','xbox')
                UNION ALL
                SELECT pcgw_id,lang,title,'catalog_original',3 FROM catalog_original_titles
                CROSS JOIN (SELECT 'english' AS lang UNION ALL SELECT 'schinese' UNION ALL SELECT 'tchinese')
            )
        ) WHERE rank=1""")
    for field, language in (
        ('name_zh', 'schinese'), ('name_en', 'english'), ('name_zh_hant', 'tchinese'),
    ):
        db.execute(f"DROP TRIGGER IF EXISTS web_evidence_{field}")
        clear = ("""AND NOT (NEW.name_zh IS NULL AND NOT EXISTS (
                 SELECT 1 FROM preferred_web_titles WHERE pcgw_id=NEW.pcgw_id AND locale='schinese'))"""
                 if field == 'name_zh' else '')
        db.execute(f"""CREATE TRIGGER web_evidence_{field}
            BEFORE UPDATE OF {field} ON games
            WHEN NEW.{field} IS NOT OLD.{field} {clear} AND NOT EXISTS (
                SELECT 1 FROM preferred_web_titles WHERE pcgw_id=NEW.pcgw_id
                AND locale='{language}' AND title=NEW.{field})
            BEGIN SELECT RAISE(ABORT,'Display name requires verified webpage evidence or accepted API evidence'); END""")


def apply_pages(db, page_ids):
    for page in page_ids:
        titles = dict(db.execute('SELECT locale,title FROM preferred_web_titles WHERE pcgw_id=?', (page,)))
        names = [titles.get(lang) for lang in ('english','schinese','tchinese')]
        db.execute("""UPDATE games SET name_en=COALESCE(?,name_en),
            name_zh=COALESCE(?,name_zh),name_zh_hant=COALESCE(?,name_zh_hant) WHERE pcgw_id=?""", (*names,page))
