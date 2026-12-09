{-# LANGUAGE GeneralizedNewtypeDeriving,UnboxedTuples #-} 
newtype T m a = T (m a) deriving (PrimMonad)
