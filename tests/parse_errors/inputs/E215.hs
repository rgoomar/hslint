{-# LANGUAGE CPP #-}
module M where
#if FOO(,)
x = 1
#endif
