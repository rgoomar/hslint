{-# LANGUAGE RankNTypes #-}; data S a = forall b . Show b => S b
