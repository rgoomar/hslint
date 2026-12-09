{-# LANGUAGE BangPatterns #-}; foo = let !(Just x) = Nothing in 3
