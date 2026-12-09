{-# LANGUAGE CPP #-}
module M where
#if __GLASGOW_HASKELL__ >= 914
x = (1)
#else
y = (2)
#endif
