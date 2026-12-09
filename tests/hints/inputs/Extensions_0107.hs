{-# LANGUAGE BangPatterns #-} 
foo x = let !y = x in y
