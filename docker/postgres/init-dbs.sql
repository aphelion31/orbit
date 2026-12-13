SELECT 'CREATE DATABASE db_orbit_pulsar'
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'db_orbit_pulsar')\gexec

SELECT 'CREATE DATABASE db_orbit_saturn'
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'db_orbit_saturn')\gexec

SELECT 'CREATE DATABASE db_orbit_mercury'
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'db_orbit_mercury')\gexec

SELECT 'CREATE DATABASE db_orbit_venus'
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'db_orbit_venus')\gexec

SELECT 'CREATE DATABASE db_orbit_klyro'
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'db_orbit_klyro')\gexec

SELECT 'CREATE DATABASE db_orbit_relay'
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'db_orbit_relay')\gexec

\connect db_orbit_pulsar
CREATE EXTENSION IF NOT EXISTS vector;
