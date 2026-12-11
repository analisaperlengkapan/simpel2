-- Reverse 008: remove the permanent-admin invariant triggers.
DROP TRIGGER IF EXISTS users_permanent_admin ON authenc.users;
DROP TRIGGER IF EXISTS user_roles_permanent_admin ON authenc.user_roles;
DROP FUNCTION IF EXISTS authenc.enforce_permanent_admin();
