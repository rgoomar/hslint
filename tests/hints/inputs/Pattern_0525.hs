{-# LANGUAGE BangPatterns #-}; foo = let !(I# x) = 4 in x
