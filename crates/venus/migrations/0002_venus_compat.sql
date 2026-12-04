-- Widen user.password from VARCHAR(60) to VARCHAR(255) so Argon2id PHC hashes (~97 chars)
-- fit alongside existing Umami bcrypt hashes (60 chars) without breaking existing databases.
ALTER TABLE "user" ALTER COLUMN "password" TYPE VARCHAR(255);

-- Seed Umami's default system admin (admin / umami) on fresh databases only.
INSERT INTO "user" ("user_id", "username", "role", "password")
SELECT
    '41e2b680-648e-4b09-bcd7-3e2b10c06264'::uuid,
    'admin',
    'admin',
    '$2b$10$BUli0c.muyCW1ErNJc3jL.vFRFtFJWrT8/GcR4A.sUdCznaXiqFXa'
WHERE NOT EXISTS (SELECT 1 FROM "user");
