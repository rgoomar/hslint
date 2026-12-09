{-# LANGUAGE CPP #-}
module M where
#if FOO (4) || 1
x = 1
#endif
