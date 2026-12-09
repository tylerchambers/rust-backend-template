ALTER TABLE sessions
    ADD COLUMN device_label text NOT NULL DEFAULT 'Unknown device'
        CHECK (length(device_label) BETWEEN 1 AND 64),
    ADD COLUMN country_code text CHECK (country_code ~ '^[A-Z]{2}$');
